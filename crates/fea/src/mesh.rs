//! A solid divided into tetrahedra: points are put on its edges, then on its
//! faces, then inside, until every piece is small and round enough
//! (Delaunay refinement). What is flat is left out at the end, and the
//! middles of the sides on round faces are put on them.

use crate::delaunay::{Delaunay, NONE, ball};
use crate::better::{roundness, sorted, volume};
use crate::skin::{Shape, Skin};
use glam::DVec3;
use crate::same::{HashMap, HashSet};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug)]
pub struct Fineness {
    /// How long the sides may be, and the shortest that is tried for.
    pub size: f64,
    pub least: f64,
    /// How far a side may lie off a round face, as a part of its length.
    pub off: f64,
}

impl Fineness {
    /// The usual size for a solid, by its volume and surface; `fine` 1 is
    /// normal, 2 has sides half as long.
    pub fn usual(volume: f64, area: f64, fine: f64) -> Self {
        // As many pieces as fill a cube nicely, more where it is thin.
        let thick = (2.0 * volume / area.max(1e-12)).max(1e-9);
        let size = (volume / 900.0).cbrt().min(thick * 2.2).max((volume / 9000.0).cbrt()) / fine.max(0.05) * 1.6;
        Self { size, least: size / 12.0, off: 0.12 }
    }
}

/// Four corners and the six middles between them (01 12 02 03 13 23).
#[derive(Clone, Default)]
pub struct Mesh {
    pub nodes: Vec<DVec3>,
    pub tets: Vec<[u32; 10]>,
    /// The outer triangles, with the middles (01 12 02), seen from outside.
    pub skin: Vec<[u32; 6]>,
    /// The face each of them lies on.
    pub face: Vec<u32>,
    /// How many of the nodes are corners; they come first.
    pub corners: usize,
}

pub const SIDES: [(usize, usize); 6] = [(0, 1), (1, 2), (0, 2), (0, 3), (1, 3), (2, 3)];

#[derive(Clone, Copy, PartialEq, Debug)]
enum On {
    Corner(u32),
    /// An edge, and how far along it.
    Edge(u32, f64),
    Face(u32),
    Inside,
}

struct Line {
    points: Vec<DVec3>,
    along: Vec<f64>,
    faces: Vec<u32>,
    ends: [u32; 2],
}

impl Line {
    fn at(&self, s: f64) -> DVec3 {
        let i = self.along.partition_point(|x| *x <= s).clamp(1, self.along.len() - 1);
        let (a, b) = (self.along[i - 1], self.along[i]);
        self.points[i - 1].lerp(self.points[i], ((s - a) / (b - a).max(1e-300)).clamp(0.0, 1.0))
    }
}

/// A piece of an edge between two points that follow each other on it.
#[derive(Clone, Copy)]
struct Piece {
    line: u32,
    from: f64,
    to: f64,
    a: u32,
    b: u32,
    live: bool,
}

struct Work<'a> {
    d: Delaunay,
    skin: &'a Skin,
    on: Vec<On>,
    how: Fineness,
    lines: Vec<Line>,
    corner_faces: Vec<HashSet<u32>>,
    corner_lines: Vec<HashSet<u32>>,
    pieces: Vec<Piece>,
    grid: HashMap<[i32; 3], Vec<u32>>,
    cell: f64,
    todo: VecDeque<u32>,
    /// Which ones are still to be looked at.
    waits: Vec<bool>,
    fresh: Vec<u32>,
    hits: Vec<(f64, u32)>,
    most: usize,
}

/// Divide a solid. `most` tetrahedra or so at most.
pub fn divide(shape: Shape, how: Fineness, most: usize, stop: &dyn Fn() -> bool) -> Result<Mesh, String> {
    let skin = Skin::new(shape);
    if skin.shape.triangles.is_empty() {
        return Err("There is no solid to mesh.".into());
    }
    let mut w = Work {
        d: Delaunay::new(skin.lo, skin.hi),
        skin: &skin,
        on: vec![On::Inside; 4],
        how,
        lines: vec![],
        corner_faces: vec![],
        corner_lines: vec![],
        pieces: vec![],
        grid: HashMap::default(),
        cell: how.size,
        todo: VecDeque::new(),
        waits: vec![],
        fresh: vec![],
        hits: vec![],
        most,
    };
    w.edges();
    w.d.near = how.least * 0.6;
    w.seeds();
    w.refine(true, stop)?;
    w.refine(false, stop)?;
    w.finish()
}

impl Work<'_> {
    fn add(&mut self, p: DVec3, on: On) -> Option<u32> {
        let mut fresh = std::mem::take(&mut self.fresh);
        let i = self.d.insert(p, &mut fresh);
        for t in &fresh {
            if self.waits.len() <= *t as usize {
                self.waits.resize(*t as usize + 1, false);
            }
            if !std::mem::replace(&mut self.waits[*t as usize], true) {
                self.todo.push_back(*t);
            }
        }
        self.fresh = fresh;
        if i.is_some() {
            self.on.push(on);
        }
        i
    }

    /// Points on the corners and along the edges.
    fn edges(&mut self) {
        let same = (self.skin.hi - self.skin.lo).length() * 1e-7;
        let mut corners: Vec<(DVec3, u32)> = vec![];
        let edges = self.skin.shape.edges.clone();
        for (points, faces) in edges {
            let mut p = points;
            p.dedup_by(|a, b| a.distance(*b) < same);
            if p.len() < 2 {
                continue;
            }
            let closed = p[0].distance(p[p.len() - 1]) < same * 10.0;
            let line = self.lines.len() as u32;
            let mut ends = [0; 2];
            let mut at = [0; 2];
            for (k, q) in [p[0], p[p.len() - 1]].into_iter().enumerate() {
                let c = match corners.iter().position(|c| c.0.distance(q) < same * 10.0) {
                    Some(c) => c,
                    None => {
                        let Some(i) = self.add(q, On::Corner(corners.len() as u32)) else { continue };
                        corners.push((q, i));
                        self.corner_faces.push(HashSet::default());
                        self.corner_lines.push(HashSet::default());
                        corners.len() - 1
                    }
                };
                ends[k] = c as u32;
                at[k] = corners[c].1;
                self.corner_faces[c].extend(&faces);
                self.corner_lines[c].insert(line);
            }
            let mut along = vec![0.0];
            for w in p.windows(2) {
                along.push(along[along.len() - 1] + w[0].distance(w[1]));
            }
            let whole = along[along.len() - 1];
            let l = Line { points: p, along, faces, ends };
            // Evenly, short enough for the size and for how it bends.
            let mut n = (whole / self.how.size).ceil().max(if closed { 4.0 } else { 1.0 }) as usize;
            let least = ((whole / self.how.least).floor() as usize).clamp(if closed { 4 } else { 1 }, 4000);
            while n < least {
                let bent = (0..n).any(|i| {
                    let (s, t) = (whole * i as f64 / n as f64, whole * (i + 1) as f64 / n as f64);
                    let (a, b) = (l.at(s), l.at(t));
                    (1..4).any(|k| crate::mesh::off_line(l.at(s + (t - s) * k as f64 / 4.0), a, b) > self.how.off * a.distance(b))
                });
                if !bent {
                    break;
                }
                n = (n * 5 / 4 + 1).min(least);
            }
            self.lines.push(l);
            let mut last = (0.0, at[0]);
            for i in 1..=n {
                let s = whole * i as f64 / n as f64;
                let id = if i == n {
                    at[1]
                } else {
                    let q = self.lines[line as usize].at(s);
                    match self.add(q, On::Edge(line, s)) {
                        Some(id) => id,
                        None => continue,
                    }
                };
                self.piece(Piece { line, from: last.0, to: s, a: last.1, b: id, live: true });
                last = (s, id);
            }
        }
    }

    fn cells(&self, lo: DVec3, hi: DVec3) -> Vec<[i32; 3]> {
        let f = |p: DVec3| (p / self.cell).floor().as_ivec3();
        let (a, b) = (f(lo), f(hi));
        let mut out = vec![];
        for x in a.x..=b.x {
            for y in a.y..=b.y {
                for z in a.z..=b.z {
                    out.push([x, y, z]);
                }
            }
        }
        out
    }

    fn piece(&mut self, p: Piece) {
        let (a, b) = (self.d.points[p.a as usize], self.d.points[p.b as usize]);
        let (m, r) = ((a + b) / 2.0, a.distance(b) / 2.0);
        let id = self.pieces.len() as u32;
        self.pieces.push(p);
        for c in self.cells(m - DVec3::splat(r), m + DVec3::splat(r)) {
            self.grid.entry(c).or_default().push(id);
        }
    }

    /// A piece of an edge that has this point in the ball about it.
    fn crowded(&self, p: DVec3, but: impl Fn(&Piece) -> bool) -> Option<u32> {
        let cell = (p / self.cell).floor().as_ivec3().to_array();
        self.grid.get(&cell)?.iter().copied().find(|i| {
            let s = &self.pieces[*i as usize];
            s.live && !but(s) && {
                let (a, b) = (self.d.points[s.a as usize], self.d.points[s.b as usize]);
                (a - p).dot(b - p) < -1e-9 * a.distance_squared(b)
            }
        })
    }

    /// Divide a piece of an edge in the middle, and those its new point
    /// crowds. False where it is short enough already.
    fn halve(&mut self, first: u32) -> bool {
        let mut stack = vec![first];
        let mut done = false;
        while let Some(i) = stack.pop() {
            let s = self.pieces[i as usize];
            if !s.live || s.to - s.from < 2.0 * self.how.least {
                continue;
            }
            let at = (s.from + s.to) / 2.0;
            let p = self.lines[s.line as usize].at(at);
            let Some(id) = self.add(p, On::Edge(s.line, at)) else { continue };
            done = true;
            self.pieces[i as usize].live = false;
            self.piece(Piece { to: at, b: id, ..s });
            self.piece(Piece { from: at, a: id, ..s });
            let ends = self.lines[s.line as usize].ends;
            // (Two edges out of one corner would go on for ever.)
            let kin = |q: &Piece| q.line == s.line || ends.iter().any(|c| self.corner_lines[*c as usize].contains(&q.line) && [q.a, q.b].iter().any(|v| self.on[*v as usize] == On::Corner(*c)));
            if let Some(j) = self.crowded(p, kin) {
                stack.push(j);
            }
        }
        done
    }

    /// A few points on every face, far from each other: a ball has no edges.
    fn seeds(&mut self) {
        let mut of: std::collections::BTreeMap<u32, Vec<DVec3>> = Default::default();
        for (t, f) in self.skin.shape.triangles.iter().zip(&self.skin.shape.face) {
            of.entry(*f).or_default().push((t[0] + t[1] + t[2]) / 3.0);
        }
        for (f, all) in of {
            let bare = !self.lines.iter().any(|l| l.faces.contains(&f));
            let mut far: Vec<f64> = all.iter().map(|p| p.distance(all[0])).collect();
            for _ in 0..if bare { 12 } else { 1 } {
                let Some((i, d)) = far.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
                let q = all[i];
                if d > self.how.least && self.crowded(q, |_| false).is_none() && self.d.points[4..].iter().all(|x| x.distance(q) > self.how.least) {
                    self.add(q, On::Face(f));
                }
                all.iter().zip(&mut far).for_each(|(p, d)| *d = d.min(p.distance(q)));
            }
        }
    }

    fn belongs(&self, v: u32, face: u32) -> bool {
        match self.on[v as usize] {
            On::Corner(c) => self.corner_faces[c as usize].contains(&face),
            On::Edge(l, _) => self.lines[l as usize].faces.contains(&face),
            On::Face(f) => f == face,
            On::Inside => false,
        }
    }

    fn center(&self, t: u32) -> Option<(DVec3, f64)> {
        if self.d.tets[t as usize].iter().any(|v| *v < 4) {
            return None;
        }
        ball(self.d.corners(t))
    }

    /// Where the way between the middles of two neighbours goes through the
    /// surface: that side is one of the skin. (The point, the triangle.)
    fn through(&mut self, t: u32, k: usize) -> Option<(DVec3, u32)> {
        let n = self.d.next[t as usize][k];
        if n == NONE {
            return None;
        }
        let v = self.d.tets[t as usize];
        let s = crate::delaunay::SIDES[k].map(|j| v[j]);
        if s.iter().any(|i| *i < 4) {
            return None;
        }
        let p = s.map(|i| self.d.points[i as usize]);
        // (Far away where one is flat or outside: straight up from the side.)
        let up = (p[1] - p[0]).cross(p[2] - p[0]);
        let far = (self.skin.hi - self.skin.lo).length();
        let (m, _) = ring(p)?;
        let end = |t: u32, sign: f64| match self.center(t) {
            Some((c, r)) if r < 50.0 * far => c,
            _ => m + up.normalize_or_zero() * sign * far,
        };
        let (a, b) = (end(t, -1.0), end(n, 1.0));
        let mut hits = std::mem::take(&mut self.hits);
        self.skin.hits(a, b, &mut hits);
        let near = |at: f64| a.lerp(b, at).distance_squared(p[0]);
        let found = hits.iter().min_by(|x, y| near(x.0).total_cmp(&near(y.0))).map(|h| (a.lerp(b, h.0), h.1));
        self.hits = hits;
        found
    }

    fn refine(&mut self, only_faces: bool, stop: &dyn Fn() -> bool) -> Result<(), String> {
        self.todo.clear();
        self.waits = self.d.live.clone();
        for t in 0..self.d.tets.len() as u32 {
            if self.d.live[t as usize] {
                self.todo.push_back(t);
            }
        }
        let mut turns = 0usize;
        while let Some(t) = self.todo.pop_front() {
            turns += 1;
            self.waits[t as usize] = false;
            if turns % 512 == 0 && stop() {
                return Err("Stopped.".into());
            }
            if self.d.points.len() * 6 > self.most * 2 {
                return Err("The mesh would become too large: choose a coarser one, or simplify the part.".into());
            }
            if !self.d.live[t as usize] {
                continue;
            }
            let was = self.d.tets[t as usize];
            for k in 0..4 {
                if !self.d.live[t as usize] || self.d.tets[t as usize] != was {
                    break;
                }
                // (The one on the other side looks at it too, when its turn comes.)
                let n = self.d.next[t as usize][k];
                if n != NONE && self.waits[n as usize] {
                    continue;
                }
                if let Some((p, tri)) = self.through(t, k) {
                    let s = crate::delaunay::SIDES[k].map(|j| was[j]);
                    self.mend_side(s, p, tri);
                }
            }
            if only_faces || !self.d.live[t as usize] || self.d.tets[t as usize] != was {
                continue;
            }
            let Some((c, r)) = self.center(t) else { continue };
            let v = self.d.corners(t);
            let short = SIDES.iter().map(|(a, b)| v[*a].distance(v[*b])).fold(f64::MAX, f64::min);
            // (A regular one has 0.61 of its side.)
            let big = r > 0.75 * self.how.size;
            if !(big || r > 1.6 * short) || r < self.how.least || !self.skin.holds(c) {
                continue;
            }
            if let Some(i) = self.crowded(c, |_| false) {
                if big {
                    self.halve(i);
                }
                continue;
            }
            // Not so near to the surface that a flat one is left under it.
            if self.skin.nearest(c, None, r * if big { 0.35 } else { 0.5 }).is_some() {
                continue;
            }
            self.add(c, On::Inside);
        }
        Ok(())
    }

    /// A side of the skin: a point where it is too large, too far off, too
    /// narrow, or reaches over to another face.
    fn mend_side(&mut self, s: [u32; 3], p: DVec3, tri: u32) {
        let v = s.map(|i| self.d.points[i as usize]);
        let r = p.distance(v[0]);
        if r < self.how.least {
            return;
        }
        let face = self.skin.shape.face[tri as usize];
        let short = v[0].distance(v[1]).min(v[1].distance(v[2])).min(v[2].distance(v[0]));
        let off = ring(v).map_or(f64::MAX, |(m, _)| m.distance(p));
        let strange = !s.iter().all(|i| self.belongs(*i, face));
        if !(strange || r > 0.62 * self.how.size || off > self.how.off * 1.3 * r || r > 1.35 * short) {
            return;
        }
        if let Some(i) = self.crowded(p, |_| false) {
            // (Only narrow, beside an edge: good enough.)
            if (strange || r > 0.62 * self.how.size || off > self.how.off * 1.3 * r) && self.halve(i) {
                return;
            }
            return;
        }
        self.add(p, On::Face(face));
    }

    fn finish(mut self) -> Result<Mesh, String> {
        let n = self.d.tets.len();
        let whole = &self;
        let mut inside = crate::sparse::each(n, |t| {
            let t = t as u32;
            if !whole.d.live[t as usize] || whole.d.tets[t as usize].iter().any(|v| *v < 4) {
                return false;
            }
            // (Flat ones have no middle worth the name: their own.)
            let v = whole.d.corners(t);
            let own = (v[0] + v[1] + v[2] + v[3]) / 4.0;
            let at = match whole.center(t) {
                Some((c, r)) if r < (whole.skin.hi - whole.skin.lo).length() * 50.0 => c,
                _ => own,
            };
            whole.skin.holds(at)
        });
        // Which face an outer side lies on.
        let mut label: HashMap<[u32; 3], u32> = HashMap::default();
        for t in 0..n as u32 {
            for k in 0..4 {
                let m = self.d.next[t as usize][k];
                if inside[t as usize] && (m == NONE || !inside[m as usize]) {
                    let s = crate::delaunay::SIDES[k].map(|j| self.d.tets[t as usize][j]);
                    let f = self.face_of(s, t, k);
                    label.insert(sorted(s), f);
                }
            }
        }
        // Flat ones on the outside are taken off.
        loop {
            let mut off = 0;
            for t in 0..n as u32 {
                if !inside[t as usize] || roundness(self.d.corners(t)).abs() > 0.03 {
                    continue;
                }
                let v = self.d.tets[t as usize];
                let out: Vec<usize> = (0..4).filter(|k| self.d.next[t as usize][*k] == NONE || !inside[self.d.next[t as usize][*k] as usize]).collect();
                let side = |k: usize| sorted(crate::delaunay::SIDES[k].map(|j| v[j]));
                let own: Vec<u32> = out.iter().filter_map(|k| label.get(&side(*k)).copied()).collect();
                if out.is_empty() || own.len() != out.len() || own.iter().any(|f| *f != own[0]) {
                    continue;
                }
                // (With one side alone a point from inside would come out.)
                if out.len() < 2 {
                    continue;
                }
                inside[t as usize] = false;
                off += 1;
                for k in 0..4 {
                    if out.contains(&k) {
                        label.remove(&side(k));
                    } else {
                        label.insert(side(k), own[0]);
                    }
                }
            }
            if off == 0 {
                break;
            }
        }
        let keep: Vec<u32> = (0..n as u32).filter(|t| inside[*t as usize]).collect();
        if keep.is_empty() {
            return Err("The part could not be meshed: its surface is not closed, or the mesh is too coarse for it.".into());
        }
        // (The other way round: see `orient`.)
        let mut tets: Vec<[u32; 4]> = keep.iter().map(|t| self.d.tets[*t as usize]).map(|[a, b, c, d]| [b, a, c, d]).collect();
        let mut points = std::mem::take(&mut self.d.points);
        let mut outer: HashMap<[u32; 3], u32> = HashMap::default();
        for t in &keep {
            for k in 0..4 {
                let m = self.d.next[*t as usize][k];
                if m == NONE || !inside[m as usize] {
                    let s = sorted(crate::delaunay::SIDES[k].map(|j| self.d.tets[*t as usize][j]));
                    outer.insert(s, label.get(&s).copied().unwrap_or(0));
                }
            }
        }
        let mut better = crate::better::Better::new(&mut points, tets, outer);
        let (on, all, how) = (&self.on, self.skin, self.how);
        better.run(&|v, p| match on[v as usize] { On::Face(f) => all.nearest(p, Some(f), how.size).map(|x| x.0), _ => None }, &|v| on[v as usize] == On::Inside);
        tets = better.tets;
        let mut skin: Vec<([u32; 3], u32)> = better.skin.into_iter().collect();
        skin.sort_unstable();
        // Right-handed, and only the points that are used.
        let mut number: HashMap<u32, u32> = HashMap::default();
        let mut nodes = vec![];
        for t in &mut tets {
            if volume(t.map(|i| points[i as usize])) < 0.0 {
                t.swap(0, 1);
            }
            for v in t.iter_mut() {
                *v = *number.entry(*v).or_insert_with(|| {
                    nodes.push(points[*v as usize]);
                    nodes.len() as u32 - 1
                });
            }
        }
        for s in &mut skin {
            s.0 = s.0.map(|v| number[&v]);
        }
        let back: Vec<On> = {
            let mut b = vec![On::Inside; nodes.len()];
            number.iter().for_each(|(old, new)| b[*new as usize] = self.on[*old as usize]);
            b
        };
        let corners = nodes.len();
        let mut middle: HashMap<(u32, u32), u32> = HashMap::default();
        let mut mid = |a: u32, b: u32| {
            *middle.entry((a.min(b), a.max(b))).or_insert_with(|| {
                let m = (nodes[a as usize] + nodes[b as usize]) / 2.0;
                nodes.push(m);
                nodes.len() as u32 - 1
            })
        };
        let tets: Vec<[u32; 10]> = tets.iter().map(|t| std::array::from_fn(|i| if i < 4 { t[i] } else { mid(t[SIDES[i - 4].0], t[SIDES[i - 4].1]) })).collect();
        let mut faces = vec![];
        let mut out = vec![];
        for ([a, c, b], f) in skin {
            out.push([a, b, c, mid(a, b), mid(b, c), mid(a, c)]);
            faces.push(f);
        }
        let mut mesh = Mesh { nodes, tets, skin: out, face: faces, corners };
        mesh.turn_out();
        self.bend(&mut mesh, &back);
        Ok(mesh)
    }

    fn face_of(&mut self, s: [u32; 3], t: u32, k: usize) -> u32 {
        // The one that all three corners are on, if there is only one.
        let of = |v: u32| -> Vec<u32> {
            match self.on[v as usize] {
                On::Corner(c) => self.corner_faces[c as usize].iter().copied().collect(),
                On::Edge(l, _) => self.lines[l as usize].faces.clone(),
                On::Face(f) => vec![f],
                On::Inside => vec![],
            }
        };
        let (b, c) = (of(s[1]), of(s[2]));
        let mut all: Vec<u32> = of(s[0]).into_iter().filter(|f| b.contains(f) && c.contains(f)).collect();
        all.sort_unstable();
        all.dedup();
        if let [one] = all[..] {
            return one;
        }
        if let Some((_, tri)) = self.through(t, k) {
            return self.skin.shape.face[tri as usize];
        }
        let m = s.map(|i| self.d.points[i as usize]).into_iter().sum::<DVec3>() / 3.0;
        self.skin.nearest(m, None, f64::MAX).map_or(0, |x| self.skin.shape.face[x.1 as usize])
    }

    /// Put the middles of outer sides on the round faces and edges that they
    /// belong to, as far as what is under them stays sound.
    fn bend(&self, mesh: &mut Mesh, on: &[On]) {
        let mut want: HashMap<u32, DVec3> = HashMap::default();
        for (s, f) in mesh.skin.iter().zip(&mesh.face) {
            for (k, (i, j)) in [(0, 1), (1, 2), (0, 2)].into_iter().enumerate() {
                let (a, b, m) = (s[i], s[j], s[3 + k]);
                if want.contains_key(&m) {
                    continue;
                }
                let (p, q) = (mesh.nodes[a as usize], mesh.nodes[b as usize]);
                let mut to = None;
                // Between two points of one edge: on that.
                let near: Vec<usize> = match (on[a as usize], on[b as usize]) {
                    (On::Edge(l, _), _) | (_, On::Edge(l, _)) => vec![l as usize],
                    (On::Corner(x), On::Corner(y)) => {
                        let mut v: Vec<usize> = self.corner_lines[x as usize].intersection(&self.corner_lines[y as usize]).map(|l| *l as usize).collect();
                        v.sort_unstable();
                        v
                    }
                    _ => vec![],
                };
                for l in near {
                    let line = &self.lines[l];
                    let whole = line.along[line.along.len() - 1];
                    let place = |v: u32| match on[v as usize] {
                        On::Edge(x, s) if x == l as u32 => Some(vec![s]),
                        On::Corner(c) if line.ends.contains(&c) => Some([(0, 0.0), (1, whole)].into_iter().filter(|e| line.ends[e.0] == c).map(|e| e.1).collect()),
                        _ => None,
                    };
                    if !matches!(on[a as usize], On::Edge(x, _) if x != l as u32) && !matches!(on[b as usize], On::Edge(x, _) if x != l as u32) && let (Some(x), Some(y)) = (place(a), place(b)) {
                        let best = x.iter().flat_map(|x| y.iter().map(move |y| (*x, *y))).min_by(|a, b| (a.0 - a.1).abs().total_cmp(&(b.0 - b.1).abs()));
                        if let Some((x, y)) = best && (x - y).abs() < 1.7 * p.distance(q) {
                            to = Some(line.at((x + y) / 2.0));
                            break;
                        }
                    }
                }
                let to = to.or_else(|| self.skin.nearest((p + q) / 2.0, Some(*f), 0.3 * p.distance(q)).map(|x| x.0));
                if let Some(to) = to && to.distance((p + q) / 2.0) > 1e-9 * p.distance(q) {
                    want.insert(m, to);
                }
            }
        }
        let mut of: HashMap<u32, Vec<u32>> = HashMap::default();
        for (t, v) in mesh.tets.iter().enumerate() {
            v[4..].iter().filter(|m| want.contains_key(m)).for_each(|m| of.entry(*m).or_default().push(t as u32));
        }
        let mut order: Vec<_> = want.into_iter().collect();
        order.sort_by_key(|x| x.0);
        for (m, to) in order {
            let was = mesh.nodes[m as usize];
            for part in [1.0, 0.6, 0.3, 0.0] {
                mesh.nodes[m as usize] = was.lerp(to, part);
                if of[&m].iter().all(|t| mesh.sound(*t as usize)) {
                    break;
                }
            }
        }
    }
}

pub(crate) fn off_line(p: DVec3, a: DVec3, b: DVec3) -> f64 {
    (p - a).cross((b - a).normalize_or_zero()).length()
}

/// The middle of the circle through three points, and its radius.
fn ring([a, b, c]: [DVec3; 3]) -> Option<(DVec3, f64)> {
    let (b, c) = (b - a, c - a);
    let n = b.cross(c);
    let d = 2.0 * n.length_squared();
    if d < 1e-28 * b.length_squared() * c.length_squared() {
        return None;
    }
    let m = (n.cross(b) * c.length_squared() + c.cross(n) * b.length_squared()) / d;
    Some((a + m, m.length()))
}

impl Mesh {
    /// The outer triangles, turned so that they are seen from outside.
    fn turn_out(&mut self) {
        let mut across: HashMap<[u32; 3], u32> = HashMap::default();
        for t in &self.tets {
            for k in 0..4 {
                let s = crate::delaunay::SIDES[k].map(|j| t[j]);
                across.insert(sorted(s), t[k]);
            }
        }
        for s in &mut self.skin {
            let p = [s[0], s[1], s[2]].map(|i| self.nodes[i as usize]);
            let behind = self.nodes[across[&sorted([s[0], s[1], s[2]])] as usize];
            if (p[1] - p[0]).cross(p[2] - p[0]).dot(behind - p[0]) > 0.0 {
                s.swap(1, 2);
                s.swap(3, 5);
            }
        }
    }

    /// A tetrahedron is not turned inside out anywhere.
    fn sound(&self, t: usize) -> bool {
        let x = self.tets[t].map(|i| self.nodes[i as usize]);
        let flat = (x[1] - x[0]).cross(x[2] - x[0]).dot(x[3] - x[0]);
        crate::element::CHECK.iter().all(|at| crate::element::turn(&x, *at).0 > 0.15 * flat)
    }

    pub fn volume(&self) -> f64 {
        self.tets.iter().map(|t| {
            let x = t.map(|i| self.nodes[i as usize]);
            crate::element::GAUSS.iter().map(|g| crate::element::turn(&x, *g).0 / 24.0).sum::<f64>()
        }).sum()
    }

    /// How round the flattest piece is (1: regular), and how many are flat.
    pub fn quality(&self) -> (f64, usize) {
        let q = |t: &[u32; 10]| {
            let v: [DVec3; 4] = std::array::from_fn(|i| self.nodes[t[i] as usize]);
            let l: f64 = SIDES.iter().map(|(a, b)| v[*a].distance_squared(v[*b])).sum::<f64>() / 6.0;
            (v[1] - v[0]).cross(v[2] - v[0]).dot(v[3] - v[0]) * std::f64::consts::SQRT_2 / l.powf(1.5)
        };
        let all: Vec<f64> = self.tets.iter().map(q).collect();
        (all.iter().copied().fold(1.0, f64::min), all.iter().filter(|q| **q < 0.05).count())
    }
}
