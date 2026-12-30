//! 3D Sketch, as SolidWorks has it: points, lines and splines in space, held
//! by relations (Along X, Parallel, Coincident...) and dimensions, and solved
//! together. Paths for sweeps and frames for structural members.

use glam::DVec3;
use serde::{Deserialize, Serialize};

pub type P3Id = usize;
pub type E3Id = usize;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Sketch3 {
    pub points: Vec<P3>,
    pub entities: Vec<E3>,
    pub relations: Vec<R3>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct P3 {
    pub pos: DVec3,
    #[serde(default, skip_serializing_if = "is_false")]
    pub deleted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct E3 {
    pub kind: E3Kind,
    /// A centerline: drawn, held by relations, not part of the path.
    #[serde(default, skip_serializing_if = "is_false")]
    pub construction: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub deleted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum E3Kind {
    Line { a: P3Id, b: P3Id },
    /// A smooth curve through its points.
    Spline { pts: Vec<P3Id> },
    Point { p: P3Id },
    /// From `a` to `b` around `c`, counterclockwise looking down `n` (the
    /// normal of the plane it was drawn on, kept).
    Arc { c: P3Id, a: P3Id, b: P3Id, n: DVec3 },
    /// Around `c` through `r`, in the plane square to `n`.
    Circle { c: P3Id, r: P3Id, n: DVec3 },
}

/// A piece of a path, in the order it is walked.
#[derive(Clone, Debug, PartialEq)]
pub enum Seg3 {
    Line(DVec3, DVec3),
    /// Start, a point between, end.
    Arc(DVec3, DVec3, DVec3),
    Spline(Vec<DVec3>),
}

impl Seg3 {
    fn reversed(self) -> Seg3 {
        match self {
            Seg3::Line(a, b) => Seg3::Line(b, a),
            Seg3::Arc(a, m, b) => Seg3::Arc(b, m, a),
            Seg3::Spline(mut p) => {
                p.reverse();
                Seg3::Spline(p)
            }
        }
    }
}

/// An arc or circle as numbers: center, radius, normal, the start and end
/// directions from the center, and the angle swept (2π for a circle).
#[derive(Clone, Copy, Debug)]
pub struct Round {
    pub c: DVec3,
    pub r: f64,
    pub n: DVec3,
    /// Unit, from the center to the start.
    pub u: DVec3,
    pub sweep: f64,
}

impl Round {
    pub fn at(&self, angle: f64) -> DVec3 {
        let v = self.n.cross(self.u);
        self.c + (self.u * angle.cos() + v * angle.sin()) * self.r
    }

    /// The angle of a point around the center, from the start, in [0, 2π).
    pub fn angle_of(&self, p: DVec3) -> f64 {
        let d = p - self.c;
        let v = self.n.cross(self.u);
        d.dot(v).atan2(d.dot(self.u)).rem_euclid(std::f64::consts::TAU)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct R3 {
    pub kind: Rel3,
    #[serde(default, skip_serializing_if = "is_false")]
    pub deleted: bool,
}

/// Relations and dimensions of a 3D sketch.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Rel3 {
    /// A line along an axis: 0 X, 1 Y, 2 Z.
    Along(E3Id, u8),
    /// A line parallel to a main plane, square to the axis: 0 YZ, 1 ZX, 2 XY.
    ParallelPlane(E3Id, u8),
    Parallel(E3Id, E3Id),
    Perpendicular(E3Id, E3Id),
    Equal(E3Id, E3Id),
    Collinear(E3Id, E3Id),
    Coincident(P3Id, P3Id),
    Midpoint(P3Id, E3Id),
    /// A point on a line (or on its extension).
    OnLine(P3Id, E3Id),
    Fix(P3Id, DVec3),
    /// A line and an arc (or two arcs, or an end of a spline) touching
    /// without crossing.
    Tangent(E3Id, E3Id),
    /// Arcs and circles with one center.
    Concentric(E3Id, E3Id),
    /// Dimensions: the length of a line, between two points, between two
    /// lines (degrees).
    Length(E3Id, f64),
    Distance(P3Id, P3Id, f64),
    Angle(E3Id, E3Id, f64),
    Radius(E3Id, f64),
    Diameter(E3Id, f64),
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Rel3 {
    pub fn name(&self) -> &'static str {
        match self {
            Rel3::Along(_, 0) => "Along X",
            Rel3::Along(_, 1) => "Along Y",
            Rel3::Along(..) => "Along Z",
            Rel3::ParallelPlane(_, 0) => "ParallelYZ",
            Rel3::ParallelPlane(_, 1) => "ParallelZX",
            Rel3::ParallelPlane(..) => "ParallelXY",
            Rel3::Parallel(..) => "Parallel",
            Rel3::Perpendicular(..) => "Perpendicular",
            Rel3::Equal(..) => "Equal",
            Rel3::Collinear(..) => "Collinear",
            Rel3::Coincident(..) => "Coincident",
            Rel3::Midpoint(..) => "Midpoint",
            Rel3::OnLine(..) => "Coincident",
            Rel3::Fix(..) => "Fix",
            Rel3::Tangent(..) => "Tangent",
            Rel3::Concentric(..) => "Concentric",
            Rel3::Radius(..) => "Radius",
            Rel3::Diameter(..) => "Diameter",
            Rel3::Length(..) => "Length",
            Rel3::Distance(..) => "Distance",
            Rel3::Angle(..) => "Angle",
        }
    }

    /// The short mark shown beside what it holds.
    pub fn glyph(&self) -> &'static str {
        match self {
            Rel3::Along(_, 0) => "X",
            Rel3::Along(_, 1) => "Y",
            Rel3::Along(..) => "Z",
            Rel3::ParallelPlane(_, 0) => "YZ",
            Rel3::ParallelPlane(_, 1) => "ZX",
            Rel3::ParallelPlane(..) => "XY",
            Rel3::Parallel(..) => "//",
            Rel3::Perpendicular(..) => "⊥",
            Rel3::Equal(..) => "=",
            Rel3::Collinear(..) => "C",
            Rel3::Coincident(..) | Rel3::OnLine(..) => "x",
            Rel3::Midpoint(..) => "M",
            Rel3::Fix(..) => "F",
            Rel3::Tangent(..) => "T",
            Rel3::Concentric(..) => "◎",
            Rel3::Length(..) | Rel3::Distance(..) | Rel3::Angle(..) | Rel3::Radius(..) | Rel3::Diameter(..) => "",
        }
    }

    pub fn is_dimension(&self) -> bool {
        matches!(self, Rel3::Length(..) | Rel3::Distance(..) | Rel3::Angle(..) | Rel3::Radius(..) | Rel3::Diameter(..))
    }

    pub fn value(&self) -> Option<f64> {
        match self {
            Rel3::Length(_, v) | Rel3::Distance(_, _, v) | Rel3::Angle(_, _, v) | Rel3::Radius(_, v) | Rel3::Diameter(_, v) => Some(*v),
            _ => None,
        }
    }

    pub fn set_value(&mut self, x: f64) {
        if let Rel3::Length(_, v) | Rel3::Distance(_, _, v) | Rel3::Angle(_, _, v) | Rel3::Radius(_, v) | Rel3::Diameter(_, v) = self {
            *v = x;
        }
    }

    pub fn entities(&self) -> Vec<E3Id> {
        match self {
            Rel3::Along(e, _) | Rel3::ParallelPlane(e, _) | Rel3::Length(e, _) | Rel3::Midpoint(_, e) | Rel3::OnLine(_, e) | Rel3::Radius(e, _) | Rel3::Diameter(e, _) => vec![*e],
            Rel3::Parallel(a, b) | Rel3::Perpendicular(a, b) | Rel3::Equal(a, b) | Rel3::Collinear(a, b) | Rel3::Angle(a, b, _) | Rel3::Tangent(a, b) | Rel3::Concentric(a, b) => vec![*a, *b],
            _ => vec![],
        }
    }

    pub fn points(&self) -> Vec<P3Id> {
        match self {
            Rel3::Coincident(a, b) | Rel3::Distance(a, b, _) => vec![*a, *b],
            Rel3::Midpoint(p, _) | Rel3::OnLine(p, _) | Rel3::Fix(p, _) => vec![*p],
            _ => vec![],
        }
    }
}

/// How well a 3D sketch is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State3 {
    #[default]
    Under,
    Full,
    Over,
}

/// What a solve found.
#[derive(Clone, Debug, Default)]
pub struct Report3 {
    pub state: State3,
    /// Per point: held in place by the relations.
    pub defined: Vec<bool>,
    /// Relations that cannot hold, or hold twice.
    pub bad: Vec<usize>,
    pub dof: usize,
}

impl Sketch3 {
    /// A sketch from the points of the old kind: chains of lines.
    pub fn from_polyline(pts: &[DVec3], breaks: &[usize], closed: bool) -> Sketch3 {
        let mut s = Sketch3::default();
        for c in crate::extra::chains3d(pts, breaks, closed) {
            let first = s.add_point(c[0]);
            let mut last = first;
            for (i, p) in c.iter().enumerate().skip(1) {
                let to = if closed && i + 1 == c.len() && p.distance(c[0]) < 1e-9 { first } else { s.add_point(*p) };
                s.add_line(last, to, false);
                last = to;
            }
        }
        s
    }

    pub fn add_point(&mut self, pos: DVec3) -> P3Id {
        self.points.push(P3 { pos, deleted: false });
        self.points.len() - 1
    }

    pub fn add_line(&mut self, a: P3Id, b: P3Id, construction: bool) -> E3Id {
        self.entities.push(E3 { kind: E3Kind::Line { a, b }, construction, deleted: false });
        self.entities.len() - 1
    }

    pub fn add_entity(&mut self, kind: E3Kind, construction: bool) -> E3Id {
        self.entities.push(E3 { kind, construction, deleted: false });
        self.entities.len() - 1
    }

    pub fn add_relation(&mut self, kind: Rel3) -> usize {
        self.relations.push(R3 { kind, deleted: false });
        self.relations.len() - 1
    }

    pub fn p(&self, i: P3Id) -> DVec3 {
        self.points[i].pos
    }

    pub fn live_entities(&self) -> impl Iterator<Item = (E3Id, &E3)> {
        self.entities.iter().enumerate().filter(|(_, e)| !e.deleted)
    }

    pub fn live_relations(&self) -> impl Iterator<Item = (usize, &R3)> {
        self.relations.iter().enumerate().filter(|(_, r)| !r.deleted)
    }

    pub fn line(&self, e: E3Id) -> Option<(P3Id, P3Id)> {
        match self.entities.get(e)?.kind {
            E3Kind::Line { a, b } => Some((a, b)),
            _ => None,
        }
    }

    pub fn entity_points(&self, e: E3Id) -> Vec<P3Id> {
        match &self.entities[e].kind {
            E3Kind::Line { a, b } => vec![*a, *b],
            E3Kind::Spline { pts } => pts.clone(),
            E3Kind::Point { p } => vec![*p],
            E3Kind::Arc { c, a, b, .. } => vec![*c, *a, *b],
            E3Kind::Circle { c, r, .. } => vec![*c, *r],
        }
    }

    /// The ends of an entity that has two (lines, arcs, splines).
    pub fn ends(&self, e: E3Id) -> Option<(P3Id, P3Id)> {
        match &self.entities.get(e)?.kind {
            E3Kind::Line { a, b } | E3Kind::Arc { a, b, .. } => Some((*a, *b)),
            E3Kind::Spline { pts } if pts.len() >= 2 => Some((pts[0], pts[pts.len() - 1])),
            _ => None,
        }
    }

    /// An arc or circle as numbers.
    pub fn round(&self, e: E3Id) -> Option<Round> {
        round_of(&self.entities.get(e)?.kind, &|i| self.p(i))
    }

    /// Points along an entity, to draw and pick: two for a line, many for a
    /// curve (a circle's last is its first again).
    pub fn curve(&self, e: E3Id) -> Vec<DVec3> {
        match &self.entities[e].kind {
            E3Kind::Line { a, b } => vec![self.p(*a), self.p(*b)],
            E3Kind::Spline { pts } => spline_curve(&pts.iter().map(|p| self.p(*p)).collect::<Vec<_>>()),
            E3Kind::Point { p } => vec![self.p(*p)],
            E3Kind::Arc { .. } | E3Kind::Circle { .. } => {
                let Some(r) = self.round(e) else { return vec![] };
                let n = ((r.sweep / std::f64::consts::TAU) * 128.0).ceil().max(12.0) as usize;
                (0..=n).map(|i| r.at(r.sweep * i as f64 / n as f64)).collect()
            }
        }
    }

    /// Points some live entity uses.
    pub fn used_points(&self) -> Vec<bool> {
        let mut used = vec![false; self.points.len()];
        for (e, _) in self.live_entities() {
            for p in self.entity_points(e) {
                used[p] = true;
            }
        }
        used
    }

    /// Takes an entity away, with the relations on it and the points no one
    /// else uses.
    pub fn delete_entity(&mut self, e: E3Id) {
        if self.entities[e].deleted {
            return;
        }
        self.entities[e].deleted = true;
        let used = self.used_points();
        for p in self.entity_points(e) {
            if !used[p] {
                self.points[p].deleted = true;
            }
        }
        self.prune();
    }

    /// Relations on what is gone go too.
    pub fn prune(&mut self) {
        let live_e: Vec<bool> = self.entities.iter().map(|e| !e.deleted).collect();
        let live_p: Vec<bool> = self.points.iter().map(|p| !p.deleted).collect();
        for r in &mut self.relations {
            if r.kind.entities().iter().any(|e| !live_e.get(*e).copied().unwrap_or(false)) || r.kind.points().iter().any(|p| !live_p.get(*p).copied().unwrap_or(false)) {
                r.deleted = true;
            }
        }
    }

    /// Lines of the path (not centerlines), as chains of points from end to
    /// end; a chain that comes back to its start is closed (its first point
    /// again at the end).
    pub fn chains(&self) -> Vec<Vec<DVec3>> {
        let lines: Vec<(P3Id, P3Id)> = self.live_entities().filter(|(_, e)| !e.construction).filter_map(|(i, _)| self.line(i)).filter(|(a, b)| a != b).collect();
        let mut used = vec![false; lines.len()];
        let degree = |p: P3Id| lines.iter().filter(|(a, b)| *a == p || *b == p).count();
        let mut out = vec![];
        let walk = |start_line: usize, from: P3Id, used: &mut Vec<bool>| {
            let mut chain = vec![from];
            let mut at = from;
            let mut li = Some(start_line);
            while let Some(l) = li {
                used[l] = true;
                let (a, b) = lines[l];
                at = if a == at { b } else { a };
                chain.push(at);
                // On through a point only two lines meet at.
                li = if degree(at) == 2 { (0..lines.len()).find(|&k| !used[k] && (lines[k].0 == at || lines[k].1 == at)) } else { None };
            }
            chain
        };
        // Open chains from their ends first, then the loops left.
        for (l, &(a, b)) in lines.iter().enumerate() {
            if used[l] {
                continue;
            }
            let from = if degree(a) != 2 {
                a
            } else if degree(b) != 2 {
                b
            } else {
                continue;
            };
            let c = walk(l, from, &mut used);
            out.push(c.iter().map(|p| self.p(*p)).collect());
        }
        for l in 0..lines.len() {
            if !used[l] {
                let c = walk(l, lines[l].0, &mut used);
                out.push(c.iter().map(|p| self.p(*p)).collect());
            }
        }
        out
    }

    /// Splines of the path, as their points.
    pub fn splines(&self) -> Vec<Vec<DVec3>> {
        self.live_entities()
            .filter(|(_, e)| !e.construction)
            .filter_map(|(_, e)| if let E3Kind::Spline { pts } = &e.kind { Some(pts.iter().map(|p| self.p(*p)).collect::<Vec<_>>()) } else { None })
            .filter(|v| v.len() >= 2)
            .collect()
    }

    /// Something to make a path of.
    pub fn has_path(&self) -> bool {
        !self.paths().is_empty()
    }

    /// Points that are one: the same point, or held together by Coincident.
    fn roots(&self) -> Vec<P3Id> {
        let mut root: Vec<P3Id> = (0..self.points.len()).collect();
        fn find(r: &mut [P3Id], mut i: P3Id) -> P3Id {
            while r[i] != i {
                r[i] = r[r[i]];
                i = r[i];
            }
            i
        }
        for (_, r) in self.live_relations() {
            if let Rel3::Coincident(a, b) = r.kind {
                if a < root.len() && b < root.len() {
                    let (x, y) = (find(&mut root, a), find(&mut root, b));
                    root[x] = y;
                }
            }
        }
        (0..root.len()).map(|i| find(&mut root, i)).collect()
    }

    /// The path, as SolidWorks sweeps along it: lines, arcs and splines (not
    /// construction) joined end to end into chains, open ones first; each
    /// circle is a closed chain of its own.
    pub fn paths(&self) -> Vec<Vec<Seg3>> {
        let root = self.roots();
        let mut pieces: Vec<(P3Id, P3Id, Seg3)> = vec![];
        let mut out = vec![];
        for (e, ent) in self.live_entities().filter(|(_, x)| !x.construction) {
            match &ent.kind {
                E3Kind::Line { a, b } if self.p(*a).distance(self.p(*b)) > 1e-9 => pieces.push((root[*a], root[*b], Seg3::Line(self.p(*a), self.p(*b)))),
                E3Kind::Arc { a, b, .. } => {
                    if let Some(r) = self.round(e).filter(|r| r.r > 1e-9) {
                        pieces.push((root[*a], root[*b], Seg3::Arc(r.at(0.0), r.at(r.sweep / 2.0), r.at(r.sweep))));
                    }
                }
                E3Kind::Spline { pts } if pts.len() >= 2 => pieces.push((root[pts[0]], root[pts[pts.len() - 1]], Seg3::Spline(pts.iter().map(|p| self.p(*p)).collect()))),
                E3Kind::Circle { .. } => {
                    if let Some(r) = self.round(e).filter(|r| r.r > 1e-9) {
                        let q = std::f64::consts::FRAC_PI_2;
                        out.push(vec![Seg3::Arc(r.at(0.0), r.at(q), r.at(2.0 * q)), Seg3::Arc(r.at(2.0 * q), r.at(3.0 * q), r.at(0.0))]);
                    }
                }
                _ => {}
            }
        }
        let degree = |p: P3Id| pieces.iter().map(|(a, b, _)| (*a == p) as usize + (*b == p) as usize).sum::<usize>();
        let mut used = vec![false; pieces.len()];
        let walk = |start: usize, from: P3Id, used: &mut Vec<bool>| {
            let mut chain = vec![];
            let mut at = from;
            let mut next = Some(start);
            while let Some(k) = next {
                used[k] = true;
                let (a, b, seg) = &pieces[k];
                let forward = *a == at;
                chain.push(if forward { seg.clone() } else { seg.clone().reversed() });
                at = if forward { *b } else { *a };
                next = if degree(at) == 2 { (0..pieces.len()).find(|&j| !used[j] && (pieces[j].0 == at || pieces[j].1 == at)) } else { None };
            }
            chain
        };
        let mut chains = vec![];
        for k in 0..pieces.len() {
            if used[k] {
                continue;
            }
            let (a, b) = (pieces[k].0, pieces[k].1);
            let from = if degree(a) != 2 {
                a
            } else if degree(b) != 2 {
                b
            } else {
                continue;
            };
            chains.push(walk(k, from, &mut used));
        }
        for k in 0..pieces.len() {
            if !used[k] {
                let from = pieces[k].0;
                chains.push(walk(k, from, &mut used));
            }
        }
        chains.extend(out);
        chains
    }

    // -----------------------------------------------------------------
    // Convert Entities, Intersection Curve
    // -----------------------------------------------------------------

    /// A fixed point at `q`, or the one already there.
    fn fixed_point(&mut self, q: DVec3) -> P3Id {
        let used = self.used_points();
        if let Some(i) = (0..self.points.len()).find(|i| used[*i] && !self.points[*i].deleted && self.points[*i].pos.distance(q) < 1e-6) {
            return i;
        }
        let p = self.add_point(q);
        self.add_relation(Rel3::Fix(p, q));
        p
    }

    /// A curve of the model (its points, densely) as fixed sketch geometry: a
    /// line, arc or circle when it is one, else a spline through it. None
    /// when it is already there.
    pub fn add_fixed_curve(&mut self, pts: &[DVec3]) -> Option<E3Id> {
        if pts.len() < 2 {
            return None;
        }
        let (first, last) = (pts[0], pts[pts.len() - 1]);
        let size = pts.iter().fold(0.0f64, |m, q| m.max(q.distance(first)));
        if size < 1e-9 {
            return None;
        }
        let tol = 1e-4 * size.max(1.0);
        let closed = first.distance(last) < 1e-6 * size.max(1.0);
        let same = |s: &Sketch3, e: E3Id| s.curve(e).iter().all(|p| near_polyline(*p, pts) < tol * 10.0) && pts.iter().step_by((pts.len() / 8).max(1)).all(|p| near_polyline(*p, &s.curve(e)) < tol * 10.0);
        if self.live_entities().map(|(e, _)| e).collect::<Vec<_>>().into_iter().any(|e| !matches!(self.entities[e].kind, E3Kind::Point { .. }) && same(self, e)) {
            return None;
        }
        // Straight.
        let far = *pts.iter().max_by(|a, b| a.distance(first).total_cmp(&b.distance(first))).unwrap();
        let dir = (far - first).normalize();
        if !closed && pts.iter().all(|q| (*q - first).cross(dir).length() < tol) {
            let (a, b) = (self.fixed_point(first), self.fixed_point(last));
            return Some(self.add_line(a, b, false));
        }
        // On a circle.
        let (a, b, c) = (first, pts[pts.len() / 3], pts[if closed { 2 * pts.len() / 3 } else { pts.len() - 1 }]);
        if let Some((o, n)) = circumcenter(a, b, c) {
            let r = o.distance(a);
            if pts.iter().all(|q| (q.distance(o) - r).abs() < tol && (*q - o).dot(n).abs() < tol) {
                // Counterclockwise from the first point through the second.
                let n = if (a - o).cross(pts[1.min(pts.len() - 1)] - o).dot(n) >= 0.0 { n } else { -n };
                let c = self.fixed_point(o);
                if closed {
                    let rp = self.fixed_point(a);
                    return Some(self.add_entity(E3Kind::Circle { c, r: rp, n }, false));
                }
                let (pa, pb) = (self.fixed_point(first), self.fixed_point(last));
                return Some(self.add_entity(E3Kind::Arc { c, a: pa, b: pb, n }, false));
            }
        }
        let step = (pts.len() / 24).max(1);
        let mut keep: Vec<DVec3> = pts.iter().step_by(step).copied().collect();
        if keep.last().is_some_and(|q| q.distance(last) > 1e-9) {
            keep.push(last);
        }
        let ids: Vec<P3Id> = keep.iter().map(|q| self.fixed_point(*q)).collect();
        Some(self.add_entity(E3Kind::Spline { pts: ids }, false))
    }

    // -----------------------------------------------------------------
    // Trim and Extend
    // -----------------------------------------------------------------

    /// About how big the sketch is.
    fn size(&self) -> f64 {
        let used = self.used_points();
        let live: Vec<DVec3> = (0..self.points.len()).filter(|i| used[*i]).map(|i| self.p(i)).collect();
        let lo = live.iter().fold(DVec3::splat(f64::MAX), |m, p| m.min(*p));
        let hi = live.iter().fold(DVec3::splat(f64::MIN), |m, p| m.max(*p));
        if live.is_empty() { 1.0 } else { lo.distance(hi).max(1.0) }
    }

    /// Where the other entities cross a polyline: the distance along it, the
    /// place and the entity crossing.
    fn crossings(&self, poly: &[DVec3], not: E3Id) -> Vec<(f64, DVec3, E3Id)> {
        let tol = 2e-3 * self.size();
        let mut out = vec![];
        for (o, ent) in self.live_entities() {
            if o == not {
                continue;
            }
            let other = self.curve(o);
            let mut along = 0.0;
            for w in poly.windows(2) {
                let len = w[0].distance(w[1]);
                if let E3Kind::Point { p } = ent.kind {
                    let (t, q) = closest_on_seg(self.p(p), w[0], w[1]);
                    if q.distance(self.p(p)) < tol {
                        out.push((along + t * len, q, o));
                    }
                } else {
                    for v in other.windows(2) {
                        let (t, q, d) = seg_seg(w[0], w[1], v[0], v[1]);
                        if d < tol {
                            out.push((along + t * len, q, o));
                        }
                    }
                }
                along += len;
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        // One crossing per place.
        out.dedup_by(|a, b| (a.0 - b.0).abs() < tol);
        out
    }

    /// The parameter of a point on an entity: 0..1 along a line, the angle
    /// from the start around an arc or circle, the distance along a spline.
    fn param(&self, e: E3Id, q: DVec3) -> f64 {
        match &self.entities[e].kind {
            E3Kind::Line { a, b } => {
                let (a, b) = (self.p(*a), self.p(*b));
                (q - a).dot(b - a) / (b - a).length_squared().max(1e-18)
            }
            E3Kind::Arc { .. } | E3Kind::Circle { .. } => self.round(e).map_or(0.0, |r| r.angle_of(q)),
            _ => {
                let c = self.curve(e);
                along_polyline(q, &c)
            }
        }
    }

    /// Cuts the piece of `e` around `at` (a point on it) off, up to where
    /// other entities cross it, as SolidWorks' Trim (power trim): the whole
    /// entity when nothing crosses it.
    pub fn trim(&mut self, e: E3Id, at: DVec3) -> Result<(), String> {
        let curve = self.curve(e);
        let cuts: Vec<(f64, DVec3, E3Id)> = self.crossings(&curve, e).into_iter().map(|(_, q, o)| (self.param(e, q), q, o)).collect();
        let tc = self.param(e, at);
        let kind = self.entities[e].kind.clone();
        let eps = 1e-6;
        match kind {
            E3Kind::Point { .. } => {
                self.delete_entity(e);
            }
            E3Kind::Line { a, b } | E3Kind::Arc { a, b, .. } => {
                let end = if let E3Kind::Arc { .. } = kind { self.round(e).map_or(1.0, |r| r.sweep) } else { 1.0 };
                let inner: Vec<&(f64, DVec3, E3Id)> = cuts.iter().filter(|c| c.0 > eps * end.max(1.0) && c.0 < end - eps * end.max(1.0)).collect();
                let before = inner.iter().filter(|c| c.0 < tc).max_by(|x, y| x.0.total_cmp(&y.0)).copied().cloned();
                let after = inner.iter().filter(|c| c.0 > tc).min_by(|x, y| x.0.total_cmp(&y.0)).copied().cloned();
                self.drop_sizes(e);
                match (before, after) {
                    (None, None) => self.delete_entity(e),
                    (None, Some((_, q, o))) => {
                        let p = self.cut_point(q, o);
                        self.set_end(e, true, p);
                        self.drop_unused(a);
                    }
                    (Some((_, q, o)), None) => {
                        let p = self.cut_point(q, o);
                        self.set_end(e, false, p);
                        self.drop_unused(b);
                    }
                    (Some((_, q0, o0)), Some((_, q1, o1))) => {
                        let (p0, p1) = (self.cut_point(q0, o0), self.cut_point(q1, o1));
                        let construction = self.entities[e].construction;
                        self.set_end(e, false, p0);
                        let new = match kind {
                            E3Kind::Arc { c, n, .. } => self.add_entity(E3Kind::Arc { c, a: p1, b, n }, construction),
                            _ => self.add_line(p1, b, construction),
                        };
                        // The two pieces stay one line, or one circle.
                        self.add_relation(if matches!(kind, E3Kind::Arc { .. }) { Rel3::Equal(e, new) } else { Rel3::Collinear(e, new) });
                    }
                }
            }
            E3Kind::Circle { c, r, n } => {
                let inner: Vec<(f64, DVec3, E3Id)> = cuts;
                if inner.len() < 2 {
                    if inner.is_empty() {
                        self.delete_entity(e);
                        return Ok(());
                    }
                    return Err("A circle is trimmed between two places where something crosses it.".into());
                }
                // The piece around the click goes; the arc from its end on
                // around to its start stays.
                let before = inner.iter().filter(|c| c.0 < tc).max_by(|x, y| x.0.total_cmp(&y.0)).or_else(|| inner.iter().max_by(|x, y| x.0.total_cmp(&y.0))).cloned().unwrap();
                let after = inner.iter().filter(|c| c.0 > tc).min_by(|x, y| x.0.total_cmp(&y.0)).or_else(|| inner.iter().min_by(|x, y| x.0.total_cmp(&y.0))).cloned().unwrap();
                self.drop_sizes(e);
                let (pa, pb) = (self.cut_point(after.1, after.2), self.cut_point(before.1, before.2));
                self.entities[e].kind = E3Kind::Arc { c, a: pa, b: pb, n };
                self.drop_unused(r);
            }
            E3Kind::Spline { .. } => {
                if cuts.iter().any(|c| c.0 > eps && c.0 < curve.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() - eps) {
                    return Err("A spline is not cut by Trim: select it and delete it, or trim what crosses it.".into());
                }
                self.delete_entity(e);
            }
        }
        self.prune();
        Ok(())
    }

    /// What `op` does to `e`, to be shown before it is done: the pieces that
    /// go, that stay and that are new. None if it cannot be done.
    #[allow(clippy::type_complexity)]
    pub fn effect(&self, e: E3Id, op: impl FnOnce(&mut Sketch3) -> Result<(), String>) -> Option<[Vec<Vec<DVec3>>; 3]> {
        let mut after = self.clone();
        op(&mut after).ok()?;
        let whole = self.curve(e);
        // (An arc is made of chords, which differ once it is cut.)
        let long: f64 = whole.windows(2).map(|w| w[0].distance(w[1])).sum();
        let near = if matches!(self.entities[e].kind, E3Kind::Line { .. }) { 1e-6 } else { 1e-3 } * long.max(1e-3);
        let own: Vec<Vec<DVec3>> = after.entities.get(e).filter(|x| !x.deleted).map(|_| after.curve(e)).into_iter().collect();
        let new = after.live_entities().filter(|(i, _)| *i >= self.entities.len()).map(|(i, _)| after.curve(i));
        let now: Vec<Vec<DVec3>> = own.iter().cloned().chain(new).collect();
        let [mut gone, mut kept, mut added] = [vec![], vec![], vec![]];
        for (stays, run) in runs(&whole, &now, near) {
            if stays { kept.push(run) } else { gone.push(run) }
        }
        for own in &own {
            added.extend(runs(own, &[whole.clone()], near).into_iter().filter(|r| !r.0).map(|r| r.1));
        }
        Some([gone, kept, added])
    }

    /// Runs the end of `e` nearest `near` on to the next entity in its way
    /// (along a line, around an arc), as SolidWorks' Extend.
    pub fn extend(&mut self, e: E3Id, near: DVec3) -> Result<(), String> {
        let (a, b) = self.ends(e).ok_or("Extend works on lines and arcs.")?;
        let at_start = self.p(a).distance(near) < self.p(b).distance(near);
        let end = if at_start { a } else { b };
        let far = self.size() * 20.0;
        let path: Vec<DVec3> = match &self.entities[e].kind {
            E3Kind::Line { .. } => {
                let (p, q) = if at_start { (self.p(b), self.p(a)) } else { (self.p(a), self.p(b)) };
                let d = (q - p).normalize();
                vec![q, q + d * far]
            }
            E3Kind::Arc { .. } => {
                let r = self.round(e).ok_or("The arc has no size.")?;
                let rest = std::f64::consts::TAU - r.sweep;
                let n = ((rest / std::f64::consts::TAU) * 256.0).ceil().max(8.0) as usize;
                // On past the end, or back before the start.
                (0..=n).map(|i| if at_start { r.at(-rest * i as f64 / n as f64) } else { r.at(r.sweep + rest * i as f64 / n as f64) }).collect()
            }
            _ => return Err("Extend works on lines and arcs.".into()),
        };
        let tol = 2e-3 * self.size();
        let hit = self.crossings(&path, e).into_iter().find(|c| c.0 > tol).ok_or("Nothing is in the way to extend it to.")?;
        let others = self.live_entities().filter(|(o, _)| *o != e && self.entity_points(*o).contains(&end)).count();
        if others > 0 {
            return Err("That end is joined to another entity: it stays where it is.".into());
        }
        self.drop_sizes(e);
        self.points[end].pos = hit.1;
        self.hold_on(end, hit.2);
        self.prune();
        Ok(())
    }

    /// A new point where a cut falls, held on what cut there.
    fn cut_point(&mut self, q: DVec3, on: E3Id) -> P3Id {
        let p = self.add_point(q);
        self.hold_on(p, on);
        p
    }

    fn hold_on(&mut self, p: P3Id, on: E3Id) {
        match self.entities[on].kind {
            E3Kind::Point { p: q } => {
                self.add_relation(Rel3::Coincident(p, q));
            }
            E3Kind::Spline { .. } => {
                let q = self.p(p);
                self.add_relation(Rel3::Fix(p, q));
            }
            _ => {
                self.add_relation(Rel3::OnLine(p, on));
            }
        }
    }

    fn set_end(&mut self, e: E3Id, start: bool, p: P3Id) {
        match &mut self.entities[e].kind {
            E3Kind::Line { a, b } | E3Kind::Arc { a, b, .. } => *(if start { a } else { b }) = p,
            _ => {}
        }
    }

    /// Lengths and midpoints of an entity cut shorter no longer hold.
    fn drop_sizes(&mut self, e: E3Id) {
        for r in &mut self.relations {
            if matches!(r.kind, Rel3::Length(x, _) | Rel3::Midpoint(_, x) if x == e) {
                r.deleted = true;
            }
        }
    }

    /// A point no entity uses any more goes.
    fn drop_unused(&mut self, p: P3Id) {
        if !self.used_points()[p] {
            self.points[p].deleted = true;
        }
    }


    // -----------------------------------------------------------------
    // Solving
    // -----------------------------------------------------------------

    /// Moves the points so the relations hold, nearest to where they are;
    /// `drag` pulls points toward places as well (the mouse). Keeps the
    /// points as they were when the relations cannot all hold.
    pub fn solve(&mut self, drag: &[(P3Id, DVec3)]) -> Report3 {
        let vars: Vec<P3Id> = (0..self.points.len()).filter(|i| !self.points[*i].deleted).collect();
        let x0: Vec<f64> = vars.iter().flat_map(|i| self.points[*i].pos.to_array()).collect();
        let mut x = x0.clone();
        let cost = if drag.is_empty() {
            lm(self, &vars, &mut x, &[])
        } else {
            lm(self, &vars, &mut x, drag);
            let c = lm(self, &vars, &mut x, &[]);
            if c > 1e-12 {
                x = x0.clone();
                lm(self, &vars, &mut x, &[])
            } else {
                c
            }
        };
        let mut converged = cost < 1e-12;
        // A line squeezed to nothing is no way to meet the relations.
        let lines: Vec<(P3Id, P3Id)> = self
            .live_entities()
            .flat_map(|(e, x)| match x.kind {
                E3Kind::Arc { c, a, b, .. } => vec![(c, a), (c, b), (a, b)],
                E3Kind::Circle { c, r, .. } => vec![(c, r)],
                _ => self.line(e).into_iter().collect(),
            })
            .collect();
        let before = self.clone();
        write(self, &vars, &x);
        if lines.iter().any(|(a, b)| self.p(*a).distance(self.p(*b)) < 1e-6 && before.p(*a).distance(before.p(*b)) > 1e-6) {
            converged = false;
        }
        if !converged {
            x = x0;
        }
        write(self, &vars, &x);
        analyse(self, &vars, &x, converged)
    }

    /// Where the sketch stands, without moving anything.
    pub fn report(&self) -> Report3 {
        let vars: Vec<P3Id> = (0..self.points.len()).filter(|i| !self.points[*i].deleted).collect();
        let x: Vec<f64> = vars.iter().flat_map(|i| self.points[*i].pos.to_array()).collect();
        let r = residuals(self, &vars, &x, &[], None);
        let ok = r.iter().map(|v| v * v).sum::<f64>() < 1e-10;
        analyse(self, &vars, &x, ok)
    }
}

/// The arc or circle of an entity, its points read through `p`.
fn round_of(kind: &E3Kind, p: &dyn Fn(P3Id) -> DVec3) -> Option<Round> {
    match kind {
        E3Kind::Arc { c, a, b, n } => {
            let (c, a, b) = (p(*c), p(*a), p(*b));
            let n = n.try_normalize()?;
            let da = a - c - n * (a - c).dot(n);
            let r = (a - c).length();
            let u = da.try_normalize()?;
            let mut rd = Round { c, r, n, u, sweep: 0.0 };
            let s = rd.angle_of(b);
            rd.sweep = if s < 1e-9 { std::f64::consts::TAU } else { s };
            Some(rd)
        }
        E3Kind::Circle { c, r, n } => {
            let (c, q) = (p(*c), p(*r));
            let n = n.try_normalize()?;
            let u = (q - c - n * (q - c).dot(n)).try_normalize()?;
            Some(Round { c, r: (q - c).length(), n, u, sweep: std::f64::consts::TAU })
        }
        _ => None,
    }
}

/// Points of a spline's curve to draw and pick (Catmull-Rom through them).
pub fn spline_curve(p: &[DVec3]) -> Vec<DVec3> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut out = vec![];
    for i in 0..p.len() - 1 {
        let (p0, p1, p2, p3) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(p.len() - 1)]);
        for k in 0..12 {
            let t = k as f64 / 12.0;
            let (t2, t3) = (t * t, t * t * t);
            out.push(0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3));
        }
    }
    out.push(p[p.len() - 1]);
    out
}

/// The center of the circle through three points, and its normal.
pub fn circumcenter(a: DVec3, b: DVec3, c: DVec3) -> Option<(DVec3, DVec3)> {
    let (u, v) = (b - a, c - a);
    let n = u.cross(v);
    if n.length() < 1e-9 * u.length() * v.length() || n.length() < 1e-18 {
        return None;
    }
    let o = a + (n.cross(u) * v.length_squared() + v.cross(n) * u.length_squared()) / (2.0 * n.length_squared());
    Some((o, n.normalize()))
}

/// The closest point of a segment: its parameter and place.
fn closest_on_seg(p: DVec3, a: DVec3, b: DVec3) -> (f64, DVec3) {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-18)).clamp(0.0, 1.0);
    (t, a + ab * t)
}

/// The closest points of two segments: the parameter on the first, the
/// place on it, and how far apart they are.
fn seg_seg(p1: DVec3, q1: DVec3, p2: DVec3, q2: DVec3) -> (f64, DVec3, f64) {
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.length_squared(), d2.length_squared(), d2.dot(r));
    let (s, t);
    if a < 1e-18 && e < 1e-18 {
        return (0.0, p1, p1.distance(p2));
    }
    if a < 1e-18 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e < 1e-18 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let den = a * e - b * b;
            let mut s0 = if den > 1e-18 { ((b * f - c * e) / den).clamp(0.0, 1.0) } else { 0.0 };
            let mut t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t0 = 0.0;
                s0 = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t0 = 1.0;
                s0 = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = s0;
            t = t0;
        }
    }
    let (c1, c2) = (p1 + d1 * s, p2 + d2 * t);
    (s, c1, c1.distance(c2))
}

fn near_polyline(p: DVec3, poly: &[DVec3]) -> f64 {
    if poly.len() == 1 {
        return p.distance(poly[0]);
    }
    poly.windows(2).map(|w| closest_on_seg(p, w[0], w[1]).1.distance(p)).fold(f64::INFINITY, f64::min)
}

/// The runs of a curve that are on one of `others` (true) and that are not.
fn runs(c: &[DVec3], others: &[Vec<DVec3>], near: f64) -> Vec<(bool, Vec<DVec3>)> {
    let long: f64 = c.windows(2).map(|w| w[0].distance(w[1])).sum();
    let on = |p: DVec3| others.iter().any(|o| o.windows(2).any(|w| closest_on_seg(p, w[0], w[1]).1.distance(p) < near));
    let mut out: Vec<(bool, Vec<DVec3>)> = vec![];
    for w in c.windows(2) {
        let n = (w[0].distance(w[1]) / long.max(1e-12) * 400.0).ceil().max(1.0) as usize;
        for i in 0..=n {
            let p = w[0].lerp(w[1], i as f64 / n as f64);
            let now = on(p);
            match out.last_mut() {
                Some((was, run)) if *was == now => run.push(p),
                last => {
                    let from = last.and_then(|l| l.1.last().copied());
                    out.push((now, from.into_iter().chain([p]).collect()));
                }
            }
        }
    }
    out.retain(|r| r.1.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>() > long * 0.004);
    out
}

fn along_polyline(p: DVec3, poly: &[DVec3]) -> f64 {
    let mut best = (f64::INFINITY, 0.0);
    let mut along = 0.0;
    for w in poly.windows(2) {
        let (t, q) = closest_on_seg(p, w[0], w[1]);
        let len = w[0].distance(w[1]);
        if q.distance(p) < best.0 {
            best = (q.distance(p), along + t * len);
        }
        along += len;
    }
    best.1
}

fn write(s: &mut Sketch3, vars: &[P3Id], x: &[f64]) {
    for (k, i) in vars.iter().enumerate() {
        s.points[*i].pos = DVec3::new(x[k * 3], x[k * 3 + 1], x[k * 3 + 2]);
    }
}

/// Two of the three parts of a cross product: the one along the largest part
/// of `u` is always nearly zero and would count twice.
fn cross2(u: DVec3, v: DVec3) -> [f64; 2] {
    let c = u.cross(v);
    let a = u.abs();
    if a.x >= a.y && a.x >= a.z {
        [c.y, c.z]
    } else if a.y >= a.z {
        [c.z, c.x]
    } else {
        [c.x, c.y]
    }
}

/// The equations of the relations at `x`; `owners` gets, per equation, the
/// relation it comes from (`usize::MAX` for the pull of the mouse).
fn residuals(s: &Sketch3, vars: &[P3Id], x: &[f64], drag: &[(P3Id, DVec3)], mut owners: Option<&mut Vec<usize>>) -> Vec<f64> {
    let mut slot = vec![usize::MAX; s.points.len()];
    for (k, i) in vars.iter().enumerate() {
        slot[*i] = k;
    }
    let p = |i: P3Id| -> DVec3 {
        match slot.get(i).copied().filter(|k| *k != usize::MAX) {
            Some(k) => DVec3::new(x[k * 3], x[k * 3 + 1], x[k * 3 + 2]),
            None => s.points.get(i).map_or(DVec3::ZERO, |q| q.pos),
        }
    };
    let ends = |e: E3Id| s.line(e).map(|(a, b)| (p(a), p(b)));
    let dir = |e: E3Id| ends(e).map(|(a, b)| b - a);
    let unit = |e: E3Id| dir(e).map(|d| d / d.length().max(1e-9));
    let round = |e: E3Id| s.entities.get(e).and_then(|x| round_of(&x.kind, &p));
    // A spline's direction at its end nearest `q`: (end, direction out of it
    // into the curve).
    let spline_end = |e: E3Id, q: DVec3| -> Option<(DVec3, DVec3)> {
        let E3Kind::Spline { pts } = &s.entities.get(e)?.kind else { return None };
        if pts.len() < 2 {
            return None;
        }
        let (a, a1, b, b1) = (p(pts[0]), p(pts[1]), p(pts[pts.len() - 1]), p(pts[pts.len() - 2]));
        Some(if a.distance(q) <= b.distance(q) { (a, (a1 - a).normalize_or_zero()) } else { (b, (b1 - b).normalize_or_zero()) })
    };
    let roots = s.roots();
    let size = |e: E3Id| dir(e).map(|d| d.length()).or_else(|| round(e).map(|r| r.r));
    let mut out = vec![];
    for (ri, r) in s.live_relations() {
        let n0 = out.len();
        match &r.kind {
            Rel3::Along(e, k) => {
                if let Some(d) = dir(*e) {
                    let d = d.to_array();
                    for j in 0..3 {
                        if j != *k as usize {
                            out.push(d[j]);
                        }
                    }
                }
            }
            Rel3::ParallelPlane(e, k) => {
                if let Some(d) = dir(*e) {
                    out.push(d.to_array()[*k as usize]);
                }
            }
            Rel3::Parallel(a, b) => {
                if let (Some(u), Some(v)) = (unit(*a), unit(*b)) {
                    out.extend(cross2(u, v));
                }
            }
            Rel3::Perpendicular(a, b) => {
                if let (Some(u), Some(v)) = (unit(*a), unit(*b)) {
                    out.push(u.dot(v));
                }
            }
            Rel3::Equal(a, b) => {
                if let (Some(u), Some(v)) = (size(*a), size(*b)) {
                    out.push(u - v);
                }
            }
            Rel3::Collinear(a, b) => {
                if let (Some(u), Some((c, d))) = (unit(*a), ends(*b)) {
                    let (o, _) = ends(*a).unwrap();
                    out.extend(cross2(u, c - o));
                    out.extend(cross2(u, d - o));
                }
            }
            Rel3::Coincident(a, b) => out.extend((p(*a) - p(*b)).to_array()),
            Rel3::Midpoint(q, e) => {
                if let Some((a, b)) = ends(*e) {
                    out.extend((p(*q) - (a + b) * 0.5).to_array());
                }
            }
            Rel3::OnLine(q, e) => {
                if let (Some(u), Some((a, _))) = (unit(*e), ends(*e)) {
                    out.extend(cross2(u, p(*q) - a));
                } else if let Some(r) = round(*e) {
                    out.push((p(*q) - r.c).length() - r.r);
                    out.push((p(*q) - r.c).dot(r.n));
                }
            }
            Rel3::Tangent(a, b) => {
                let (la, lb) = (ends(*a), ends(*b));
                let (ra, rb) = (round(*a), round(*b));
                // The point they share, if they meet end to end.
                let joint = match (s.ends(*a), s.ends(*b)) {
                    (Some((a0, a1)), Some((b0, b1))) => [a0, a1].into_iter().find(|x| [b0, b1].iter().any(|y| roots[*x] == roots[*y])),
                    _ => None,
                };
                if let (Some(q), true) = (joint, (la.is_some() || lb.is_some()) && (ra.is_some() || rb.is_some())) {
                    let (l, r) = if la.is_some() { (*a, rb.unwrap()) } else { (*b, ra.unwrap()) };
                    let u = unit(l).unwrap_or(DVec3::X);
                    out.push(u.dot((p(q) - r.c).normalize_or_zero()));
                    out.push(u.dot(r.n));
                } else if let (Some(q), Some(r1), Some(r2)) = (joint, ra, rb) {
                    out.push((p(q) - r1.c).normalize_or_zero().cross((p(q) - r2.c).normalize_or_zero()).dot(r1.n));
                } else {
                match (la, lb, ra, rb) {
                    // A line and an arc: the line as far from the center as
                    // the radius, in the arc's plane.
                    (Some((p0, p1)), _, _, Some(r)) | (_, Some((p0, p1)), Some(r), _) => {
                        let u = (p1 - p0).normalize_or_zero();
                        let w = r.c - p0;
                        out.push((w - u * w.dot(u)).length() - r.r);
                        out.push(u.dot(r.n));
                    }
                    // Two arcs: centers as far apart as the radii add, or
                    // differ (whichever is nearer).
                    (_, _, Some(r1), Some(r2)) => {
                        let d = r1.c.distance(r2.c);
                        let (outer, inner) = (d - (r1.r + r2.r), d - (r1.r - r2.r).abs());
                        out.push(if outer.abs() <= inner.abs() { outer } else { inner });
                    }
                    _ => {
                        // A spline's end: the line along it, or the arc
                        // square to its radius there.
                        let other = |e: E3Id| ends(e).map(|(a, b)| (a + b) * 0.5).or_else(|| round(e).map(|r| r.c));
                        let (sp, o) = if spline_end(*a, DVec3::ZERO).is_some() { (*a, *b) } else { (*b, *a) };
                        let near = ends(o).map(|(x, y)| [x, y]).or_else(|| round(o).map(|r| [r.at(0.0), r.at(r.sweep)]));
                        if let (Some(near), Some(_)) = (near, other(o)) {
                            let pick = |q: DVec3| spline_end(sp, q).map(|(e, _)| e.distance(q)).unwrap_or(f64::MAX);
                            let q = if pick(near[0]) <= pick(near[1]) { near[0] } else { near[1] };
                            if let Some((_, t)) = spline_end(sp, q) {
                                if let Some(u) = unit(o) {
                                    out.extend(cross2(u, t));
                                } else if let Some(r) = round(o) {
                                    out.push(t.dot((q - r.c).normalize_or_zero()));
                                }
                            }
                        }
                    }
                }
                }
            }
            Rel3::Concentric(a, b) => {
                if let (Some(r1), Some(r2)) = (round(*a), round(*b)) {
                    out.extend((r1.c - r2.c).to_array());
                }
            }
            Rel3::Radius(e, v) => {
                if let Some(r) = round(*e) {
                    out.push(r.r - v);
                }
            }
            Rel3::Diameter(e, v) => {
                if let Some(r) = round(*e) {
                    out.push(2.0 * r.r - v);
                }
            }
            Rel3::Fix(q, at) => out.extend((p(*q) - *at).to_array()),
            Rel3::Length(e, v) => {
                if let Some(d) = dir(*e) {
                    out.push(d.length() - v);
                }
            }
            Rel3::Distance(a, b, v) => out.push(p(*a).distance(p(*b)) - v),
            Rel3::Angle(a, b, v) => {
                if let (Some(u), Some(w)) = (unit(*a), unit(*b)) {
                    // Scaled to millimetres so it weighs like the others.
                    out.push((u.dot(w).clamp(-1.0, 1.0).acos() - v.to_radians()) * 10.0);
                }
            }
        }
        if let Some(o) = owners.as_deref_mut() {
            o.resize(out.len(), ri);
        }
        let _ = n0;
    }
    // What arcs and circles are, after the relations (so a relation saying the same is not counted twice): their ends as far from
    // the center, in their plane.
    for (_, ent) in s.live_entities() {
        match &ent.kind {
            E3Kind::Arc { c, a, b, n } => {
                let (c, a, b) = (p(*c), p(*a), p(*b));
                out.push((b - c).length() - (a - c).length());
                out.push((a - c).dot(*n));
                out.push((b - c).dot(*n));
            }
            E3Kind::Circle { c, r, n } => out.push((p(*r) - p(*c)).dot(*n)),
            _ => {}
        }
    }
    if let Some(o) = owners.as_deref_mut() {
        o.resize(out.len(), INSIDE);
    }
    // The mouse pulls lightly: the relations come first.
    for (i, at) in drag {
        out.extend(((p(*i) - *at) * 0.05).to_array());
        if let Some(o) = owners.as_deref_mut() {
            o.resize(out.len(), usize::MAX);
        }
    }
    out
}

/// The owner of the equations arcs and circles hold by themselves.
const INSIDE: usize = usize::MAX - 1;

fn jacobian(s: &Sketch3, vars: &[P3Id], x: &[f64], drag: &[(P3Id, DVec3)], m: usize) -> Vec<Vec<f64>> {
    let n = x.len();
    let mut j = vec![vec![0.0; n]; m];
    let mut xp = x.to_vec();
    for c in 0..n {
        let h = 1e-6 * x[c].abs().max(1.0);
        xp[c] = x[c] + h;
        let rp = residuals(s, vars, &xp, drag, None);
        xp[c] = x[c] - h;
        let rm = residuals(s, vars, &xp, drag, None);
        xp[c] = x[c];
        for r in 0..m.min(rp.len()).min(rm.len()) {
            j[r][c] = (rp[r] - rm[r]) / (2.0 * h);
        }
    }
    j
}

fn norm2(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

/// Levenberg-Marquardt; returns the remaining squared error.
fn lm(s: &Sketch3, vars: &[P3Id], x: &mut Vec<f64>, drag: &[(P3Id, DVec3)]) -> f64 {
    let n = x.len();
    let mut r = residuals(s, vars, x, drag, None);
    let mut cost = norm2(&r);
    if n == 0 || r.is_empty() {
        return cost;
    }
    let mut lambda = 1e-3;
    for _ in 0..200 {
        if cost < 1e-20 {
            break;
        }
        let m = r.len();
        let j = jacobian(s, vars, x, drag, m);
        // (JᵀJ + λ diag) dx = -Jᵀr
        let mut a = vec![vec![0.0; n]; n];
        let mut g = vec![0.0; n];
        for row in 0..m {
            let jr = &j[row];
            for c in 0..n {
                if jr[c] == 0.0 {
                    continue;
                }
                g[c] += jr[c] * r[row];
                for c2 in 0..n {
                    a[c][c2] += jr[c] * jr[c2];
                }
            }
        }
        let mut improved = false;
        for _ in 0..12 {
            let mut aa = a.clone();
            for c in 0..n {
                aa[c][c] += lambda * (1.0 + a[c][c]);
            }
            let Some(dx) = gauss(aa, g.iter().map(|v| -v).collect()) else {
                lambda *= 10.0;
                continue;
            };
            let xn: Vec<f64> = x.iter().zip(&dx).map(|(a, b)| a + b).collect();
            let rn = residuals(s, vars, &xn, drag, None);
            let cn = norm2(&rn);
            if cn < cost {
                *x = xn;
                r = rn;
                let step = dx.iter().map(|v| v * v).sum::<f64>();
                let gained = cost - cn;
                cost = cn;
                lambda = (lambda * 0.3).max(1e-12);
                improved = true;
                if step < 1e-24 || gained < 1e-22 {
                    return cost;
                }
                break;
            }
            lambda *= 10.0;
        }
        if !improved {
            break;
        }
    }
    cost
}

fn gauss(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let piv = (c..n).max_by(|i, j| a[*i][c].abs().total_cmp(&a[*j][c].abs()))?;
        if a[piv][c].abs() < 1e-300 {
            return None;
        }
        a.swap(c, piv);
        b.swap(c, piv);
        for r in c + 1..n {
            let f = a[r][c] / a[c][c];
            if f != 0.0 {
                for k in c..n {
                    a[r][k] -= f * a[c][k];
                }
                b[r] -= f * b[c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for c in (0..n).rev() {
        let s: f64 = (c + 1..n).map(|k| a[c][k] * x[k]).sum();
        x[c] = (b[c] - s) / a[c][c];
    }
    Some(x)
}

/// Which points are held, which relations fight or repeat, how many ways the
/// sketch can still move.
fn analyse(s: &Sketch3, vars: &[P3Id], x: &[f64], converged: bool) -> Report3 {
    let mut owners = vec![];
    let r = residuals(s, vars, x, &[], Some(&mut owners));
    let (n, m) = (x.len(), r.len());
    let mut bad = vec![];
    for (i, v) in r.iter().enumerate() {
        if v.abs() > 1e-6 && owners[i] < INSIDE && !bad.contains(&owners[i]) {
            bad.push(owners[i]);
        }
    }
    let mut defined = vec![true; s.points.len()];
    let mut rank = 0;
    if n > 0 {
        let j = if m > 0 { jacobian(s, vars, x, &[], m) } else { vec![] };
        // Rows that add nothing: relations said twice.
        let mut basis: Vec<Vec<f64>> = vec![];
        for (i, row) in j.iter().enumerate() {
            let mut v = row.clone();
            let n0 = v.iter().map(|a| a * a).sum::<f64>().sqrt();
            for b in &basis {
                let d: f64 = v.iter().zip(b).map(|(a, c)| a * c).sum();
                for (a, c) in v.iter_mut().zip(b) {
                    *a -= d * c;
                }
            }
            let n1 = v.iter().map(|a| a * a).sum::<f64>().sqrt();
            if n1 <= 1e-6 * n0.max(1e-12) {
                if n0 > 1e-12 && owners[i] < INSIDE && !bad.contains(&owners[i]) {
                    bad.push(owners[i]);
                }
            } else {
                basis.push(v.into_iter().map(|a| a / n1).collect());
            }
        }
        rank = basis.len();
        // A variable is free when some motion the equations allow moves it:
        // it has a part outside the space the rows span.
        for k in 0..n {
            let mut e = vec![0.0; n];
            e[k] = 1.0;
            for b in &basis {
                let d = b[k];
                for (a, c) in e.iter_mut().zip(b) {
                    *a -= d * c;
                }
            }
            if e.iter().map(|a| a * a).sum::<f64>().sqrt() > 1e-6 {
                defined[vars[k / 3]] = false;
            }
        }
    }
    let used = s.used_points();
    for (i, d) in defined.iter_mut().enumerate() {
        if !used.get(i).copied().unwrap_or(false) || s.points[i].deleted {
            *d = true;
        }
    }
    let dof = n.saturating_sub(rank);
    let all_held = vars.iter().all(|i| defined[*i] || !used[*i]);
    let fights = r.iter().zip(&owners).any(|(v, o)| *o == INSIDE && v.abs() > 1e-6);
    let state = if !converged || !bad.is_empty() || fights {
        State3::Over
    } else if all_held {
        State3::Full
    } else {
        State3::Under
    };
    Report3 { state, defined, bad, dof }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l_frame() -> (Sketch3, E3Id, E3Id) {
        let mut s = Sketch3::default();
        let a = s.add_point(DVec3::new(0.0, 0.0, 0.0));
        let b = s.add_point(DVec3::new(98.0, 3.0, -2.0));
        let c = s.add_point(DVec3::new(97.0, 4.0, 51.0));
        let l1 = s.add_line(a, b, false);
        let l2 = s.add_line(b, c, false);
        (s, l1, l2)
    }

    #[test]
    fn relations_and_dimensions_hold() {
        let (mut s, l1, l2) = l_frame();
        s.add_relation(Rel3::Fix(0, DVec3::ZERO));
        s.add_relation(Rel3::Along(l1, 0));
        s.add_relation(Rel3::Along(l2, 2));
        s.add_relation(Rel3::Length(l1, 100.0));
        s.add_relation(Rel3::Length(l2, 50.0));
        let r = s.solve(&[]);
        assert_eq!(r.state, State3::Full, "{r:?}");
        assert!(s.p(1).distance(DVec3::new(100.0, 0.0, 0.0)) < 1e-6, "{}", s.p(1));
        assert!(s.p(2).distance(DVec3::new(100.0, 0.0, 50.0)) < 1e-6, "{}", s.p(2));
        assert_eq!(s.chains().len(), 1);
        assert_eq!(s.chains()[0].len(), 3);
    }

    #[test]
    fn under_and_over_defined() {
        let (mut s, l1, l2) = l_frame();
        s.add_relation(Rel3::Along(l1, 0));
        assert_eq!(s.solve(&[]).state, State3::Under);
        // Along X and Along Y on one line cannot both hold.
        let before = s.clone();
        s.add_relation(Rel3::Along(l1, 1));
        let r = s.solve(&[]);
        assert_eq!(r.state, State3::Over);
        assert_eq!(s.points, before.points, "the points stay where they were");
        // Perpendicular and an angle of 90° say the same thing twice.
        let mut t = before.clone();
        t.add_relation(Rel3::Perpendicular(l1, l2));
        assert_eq!(t.solve(&[]).state, State3::Under);
        t.add_relation(Rel3::Angle(l1, l2, 90.0));
        assert_eq!(t.solve(&[]).state, State3::Over);
    }

    #[test]
    fn angle_parallel_and_drag() {
        let (mut s, l1, l2) = l_frame();
        s.add_relation(Rel3::Fix(0, DVec3::ZERO));
        s.add_relation(Rel3::Fix(1, DVec3::new(98.0, 3.0, -2.0)));
        s.add_relation(Rel3::Angle(l1, l2, 60.0));
        assert_ne!(s.solve(&[]).state, State3::Over);
        let (u, v) = ((s.p(1) - s.p(0)).normalize(), (s.p(2) - s.p(1)).normalize());
        assert!((u.dot(v).acos().to_degrees() - 60.0).abs() < 1e-5);
        // A dragged point follows the mouse as far as the relations let it.
        let mut t = l_frame().0;
        t.add_relation(Rel3::Along(0, 0));
        t.solve(&[(2, DVec3::new(120.0, 30.0, 40.0))]);
        assert!(t.p(2).distance(DVec3::new(120.0, 30.0, 40.0)) < 1.0, "{}", t.p(2));
        assert!((t.p(1).y - t.p(0).y).abs() < 1e-6 && (t.p(1).z - t.p(0).z).abs() < 1e-6);
    }

    #[test]
    fn chains_loops_and_the_old_kind() {
        let pts = [DVec3::ZERO, DVec3::X * 10.0, DVec3::new(10.0, 10.0, 0.0), DVec3::new(0.0, 0.0, 30.0), DVec3::new(0.0, 0.0, 60.0)];
        let s = Sketch3::from_polyline(&pts, &[3], false);
        let c = s.chains();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0], pts[..3].to_vec());
        let closed = Sketch3::from_polyline(&pts[..3], &[], true);
        let c = closed.chains();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].len(), 4);
        assert_eq!(c[0][0], c[0][3]);
        // Centerlines are not part of the path.
        let mut t = Sketch3::default();
        let a = t.add_point(DVec3::ZERO);
        let b = t.add_point(DVec3::X);
        t.add_line(a, b, true);
        assert!(!t.has_path());
    }

    #[test]
    fn arcs_tangent_and_paths() {
        // A line along X, then an arc turning up into Z around (100, 0, 20).
        let mut s = Sketch3::default();
        let a = s.add_point(DVec3::ZERO);
        let b = s.add_point(DVec3::new(100.0, 0.0, 0.0));
        let c = s.add_point(DVec3::new(100.0, 0.0, 20.0));
        let e = s.add_point(DVec3::new(121.0, 0.0, 20.0));
        let l = s.add_line(a, b, false);
        let arc = s.add_entity(E3Kind::Arc { c, a: b, b: e, n: -DVec3::Y }, false);
        // The end is a bit off the circle: the arc pulls it on.
        let r = s.solve(&[]);
        assert_ne!(r.state, State3::Over, "{r:?}");
        let rd = s.round(arc).unwrap();
        assert!((s.p(e).distance(s.p(c)) - rd.r).abs() < 1e-6);
        s.add_relation(Rel3::Tangent(l, arc));
        s.add_relation(Rel3::Radius(arc, 25.0));
        assert_ne!(s.solve(&[]).state, State3::Over);
        let rd = s.round(arc).unwrap();
        assert!((rd.r - 25.0).abs() < 1e-6, "{}", rd.r);
        let u = (s.p(b) - s.p(a)).normalize();
        assert!(u.dot((s.p(b) - rd.c).normalize()).abs() < 1e-6, "tangent at the joint: {} {} {} {:?}", s.p(a), s.p(b), rd.c, s.report());
        // One path: a line then an arc, in order.
        let paths = s.paths();
        assert_eq!(paths.len(), 1);
        assert!(matches!(paths[0][0], Seg3::Line(..)) && matches!(paths[0][1], Seg3::Arc(..)), "{paths:?}");
        // A circle is a path of its own, closed.
        let cc = s.add_point(DVec3::new(0.0, 50.0, 0.0));
        let rr = s.add_point(DVec3::new(10.0, 50.0, 0.0));
        s.add_entity(E3Kind::Circle { c: cc, r: rr, n: DVec3::Z }, false);
        assert_eq!(s.paths().len(), 2);
    }

    #[test]
    fn trim_and_extend() {
        // Two lines crossing like a plus, and a third short of the first.
        let mut s = Sketch3::default();
        let (a, b) = (s.add_point(DVec3::new(-50.0, 0.0, 0.0)), s.add_point(DVec3::new(50.0, 0.0, 0.0)));
        let (c, d) = (s.add_point(DVec3::new(0.0, -50.0, 0.0)), s.add_point(DVec3::new(0.0, 50.0, 0.0)));
        let h = s.add_line(a, b, false);
        let v = s.add_line(c, d, false);
        s.trim(h, DVec3::new(30.0, 0.0, 0.0)).unwrap();
        let (p, q) = s.line(h).unwrap();
        assert!(s.p(p).distance(DVec3::new(-50.0, 0.0, 0.0)) < 1e-9);
        assert!(s.p(q).distance(DVec3::ZERO) < 1e-6, "{}", s.p(q));
        assert!(s.relations.iter().any(|r| r.kind == Rel3::OnLine(q, v)));
        // The middle of a line crossed twice goes, the two ends stay.
        let (e, f) = (s.add_point(DVec3::new(-20.0, 30.0, 0.0)), s.add_point(DVec3::new(-20.0, -30.0, 0.0)));
        s.add_line(e, f, false);
        let (g, k) = (s.add_point(DVec3::new(-40.0, 10.0, 0.0)), s.add_point(DVec3::new(40.0, 10.0, 0.0)));
        let w = s.add_line(g, k, false);
        // Known before it is done: the piece that goes, and the two that stay.
        let [gone, kept, added] = s.effect(w, |k| k.trim(w, DVec3::new(-10.0, 10.0, 0.0))).unwrap();
        assert_eq!((gone.len(), kept.len(), added.len()), (1, 2, 0), "{gone:?} {kept:?}");
        assert!(gone[0][0].distance(DVec3::new(-20.0, 10.0, 0.0)) < 0.5 && gone[0].last().unwrap().distance(DVec3::new(0.0, 10.0, 0.0)) < 0.5, "{gone:?}");
        s.trim(w, DVec3::new(-10.0, 10.0, 0.0)).unwrap();
        let lines: Vec<_> = s.live_entities().filter_map(|(i, _)| s.line(i)).collect();
        assert_eq!(lines.len(), 5, "{lines:?}");
        assert_ne!(s.solve(&[]).state, State3::Over);
        // A line short of the vertical one runs on to it.
        let (m, n) = (s.add_point(DVec3::new(20.0, 40.0, 0.0)), s.add_point(DVec3::new(10.0, 40.0, 0.0)));
        let x = s.add_line(m, n, false);
        s.extend(x, DVec3::new(11.0, 40.0, 0.0)).unwrap();
        assert!(s.p(n).distance(DVec3::new(0.0, 40.0, 0.0)) < 1e-6, "{}", s.p(n));
        // Nothing crosses it: the whole line goes.
        let (y, z) = (s.add_point(DVec3::new(0.0, 0.0, 10.0)), s.add_point(DVec3::new(0.0, 0.0, 20.0)));
        let lone = s.add_line(y, z, false);
        s.trim(lone, DVec3::new(0.0, 0.0, 15.0)).unwrap();
        assert!(s.entities[lone].deleted);
    }

    #[test]
    fn trim_a_circle_and_convert_curves() {
        let mut s = Sketch3::default();
        let (c, r) = (s.add_point(DVec3::ZERO), s.add_point(DVec3::new(10.0, 0.0, 0.0)));
        let circle = s.add_entity(E3Kind::Circle { c, r, n: DVec3::Z }, false);
        let (a, b) = (s.add_point(DVec3::new(-20.0, 0.0, 0.0)), s.add_point(DVec3::new(20.0, 0.0, 0.0)));
        s.add_line(a, b, false);
        // The upper half clicked goes; the lower half stays as an arc.
        s.trim(circle, DVec3::new(0.0, 10.0, 0.0)).unwrap();
        let rd = s.round(circle).unwrap();
        assert!(matches!(s.entities[circle].kind, E3Kind::Arc { .. }));
        assert!((rd.sweep - std::f64::consts::PI).abs() < 1e-3, "{}", rd.sweep);
        assert!(rd.at(rd.sweep / 2.0).y < -9.0, "{}", rd.at(rd.sweep / 2.0));
        // Model curves: straight, round, and neither.
        let mut t = Sketch3::default();
        let line: Vec<DVec3> = (0..=10).map(|i| DVec3::new(i as f64, 2.0 * i as f64, 0.0)).collect();
        let l = t.add_fixed_curve(&line).unwrap();
        assert!(t.line(l).is_some());
        assert!(t.add_fixed_curve(&line).is_none(), "not twice");
        let ring: Vec<DVec3> = (0..=64).map(|i| {
            let a = i as f64 / 64.0 * std::f64::consts::TAU;
            DVec3::new(5.0 * a.cos(), 0.0, 5.0 * a.sin())
        }).collect();
        let k = t.add_fixed_curve(&ring).unwrap();
        assert!(matches!(t.entities[k].kind, E3Kind::Circle { .. }));
        let half: Vec<DVec3> = ring[..33].to_vec();
        let h = t.add_fixed_curve(&half).unwrap();
        let rd = t.round(h).unwrap();
        assert!((rd.sweep - std::f64::consts::PI).abs() < 1e-6 && (rd.r - 5.0).abs() < 1e-6);
        assert!(rd.at(rd.sweep / 2.0).distance(half[16]) < 1e-6, "it bends the way the curve did");
        let wave: Vec<DVec3> = (0..=40).map(|i| DVec3::new(i as f64, (i as f64 * 0.3).sin() * 4.0, i as f64 * 0.1)).collect();
        let w = t.add_fixed_curve(&wave).unwrap();
        assert!(matches!(t.entities[w].kind, E3Kind::Spline { .. }));
        assert_eq!(t.solve(&[]).state, State3::Full);
    }
}
