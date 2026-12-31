//! Numeric geometric constraint solver.
//!
//! Unknowns are free point coordinates and circle radii. Every constraint
//! contributes one or more residual equations. We minimise them with a
//! damped, minimum-norm Gauss-Newton (Levenberg-Marquardt in the
//! `J Jᵀ` form), which keeps under-defined geometry close to where the user
//! drew it — the same feel as dragging in SolidWorks.
//!
//! After solving, the Jacobian's null space tells which unknowns are still
//! free, giving per-entity "under/fully defined" colouring.

use glam::DVec2;
use std::cell::RefCell;
use std::collections::HashMap;

use crate::sketch::{Constraint, OffsetItem, DefinitionState, DistOrient, EntityKind, Sketch, point_line_distance};

#[derive(Clone, Debug, Default)]
pub struct SolveReport {
    pub converged: bool,
    pub state: DefinitionState,
    /// Indexed by point id.
    pub point_defined: Vec<bool>,
    /// Indexed by entity id (only meaningful for circles).
    pub radius_defined: Vec<bool>,
    /// Constraints that are unmet, and dimensions whose value the rest gives
    /// already (draw red).
    pub bad_constraints: Vec<usize>,
    /// Relations that hold and say (in part) what the ones before them say.
    /// They fight nothing: two horizontal lines may be parallel too.
    pub repeated: Vec<usize>,
    /// Remaining degrees of freedom.
    pub dof: usize,
}

#[derive(Clone, Copy)]
enum Var {
    X(usize),
    Y(usize),
    R(usize),
}

struct System {
    vars: Vec<Var>,
    px: HashMap<usize, usize>,
    py: HashMap<usize, usize>,
    pr: HashMap<usize, usize>,
}

impl System {
    fn build(s: &Sketch) -> Self {
        let mut vars = vec![];
        let (mut px, mut py, mut pr) = (HashMap::new(), HashMap::new(), HashMap::new());
        for (i, p) in s.points.iter().enumerate() {
            if p.deleted || p.fixed {
                continue;
            }
            px.insert(i, vars.len());
            vars.push(Var::X(i));
            py.insert(i, vars.len());
            vars.push(Var::Y(i));
        }
        for (i, e) in s.live_entities() {
            if let (EntityKind::Circle { .. }, None) = (e.kind, e.converted) {
                pr.insert(i, vars.len());
                vars.push(Var::R(i));
            }
        }
        System { vars, px, py, pr }
    }

    /// The system of only these unknowns (indices into `vars`); the others
    /// are read from the sketch as they are.
    fn subset(&self, ks: &[usize]) -> Self {
        let (mut px, mut py, mut pr) = (HashMap::new(), HashMap::new(), HashMap::new());
        let vars: Vec<Var> = ks.iter().map(|&k| self.vars[k]).collect();
        for (j, v) in vars.iter().enumerate() {
            match *v {
                Var::X(i) => px.insert(i, j),
                Var::Y(i) => py.insert(i, j),
                Var::R(i) => pr.insert(i, j),
            };
        }
        System { vars, px, py, pr }
    }

    fn read(&self, s: &Sketch) -> Vec<f64> {
        self.vars
            .iter()
            .map(|v| match *v {
                Var::X(i) => s.points[i].pos.x,
                Var::Y(i) => s.points[i].pos.y,
                Var::R(i) => s.radius(i).unwrap_or(0.0),
            })
            .collect()
    }

    fn write(&self, s: &mut Sketch, x: &[f64]) {
        for (k, v) in self.vars.iter().enumerate() {
            match *v {
                Var::X(i) => s.points[i].pos.x = x[k],
                Var::Y(i) => s.points[i].pos.y = x[k],
                Var::R(i) => {
                    if let EntityKind::Circle { radius, .. } = &mut s.entities[i].kind {
                        *radius = x[k];
                    }
                }
            }
        }
    }
}

/// Evaluation context reading geometry from the variable vector.
struct Ctx<'a> {
    s: &'a Sketch,
    sys: &'a System,
    x: &'a [f64],
    /// When given, every unknown read is noted here: what an equation
    /// depends on.
    seen: Option<&'a RefCell<Vec<usize>>>,
    /// Horizontal and Vertical turn a line: making it shorter does not bring
    /// it nearer to them.
    turn: bool,
}

impl Ctx<'_> {
    fn note(&self, k: usize) -> usize {
        if let Some(s) = self.seen {
            s.borrow_mut().push(k);
        }
        k
    }
    fn p(&self, id: usize) -> DVec2 {
        let base = self.s.points[id].pos;
        DVec2::new(
            self.sys.px.get(&id).map_or(base.x, |&k| self.x[self.note(k)]),
            self.sys.py.get(&id).map_or(base.y, |&k| self.x[self.note(k)]),
        )
    }
    fn r(&self, e: usize) -> f64 {
        match self.s.entities[e].kind {
            EntityKind::Circle { radius, .. } => self.sys.pr.get(&e).map_or(radius, |&k| self.x[self.note(k)]),
            EntityKind::Arc { center, start, .. } => self.p(start).distance(self.p(center)),
            _ => 0.0,
        }
    }
    fn line(&self, e: usize) -> Option<(DVec2, DVec2)> {
        match self.s.entities.get(e)?.kind {
            EntityKind::Line { a, b } => Some((self.p(a), self.p(b))),
            _ => None,
        }
    }
    /// How long a line was, to how long it is (only where lines are turned).
    fn grown(&self, e: usize, a: DVec2, b: DVec2) -> f64 {
        match self.s.line_points(e) {
            Some((p, q)) if self.turn => self.s.p(p).distance(self.s.p(q)) / a.distance(b).max(1e-9),
            _ => 1.0,
        }
    }
    fn center(&self, e: usize) -> Option<DVec2> {
        self.s.center(e).map(|c| self.p(c))
    }
}

fn wrap_angle(a: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let mut a = a.rem_euclid(tau);
    if a > std::f64::consts::PI {
        a -= tau;
    }
    a
}

fn norm_cross(u: DVec2, v: DVec2) -> f64 {
    let l = u.length() * v.length();
    if l < 1e-12 { 0.0 } else { u.perp_dot(v) / l }
}

fn norm_dot(u: DVec2, v: DVec2) -> f64 {
    let l = u.length() * v.length();
    if l < 1e-12 { 0.0 } else { u.dot(v) / l }
}

/// End point two line/arc entities have in common.
fn shared_end(s: &Sketch, e1: usize, e2: usize) -> Option<usize> {
    let ends = |e: usize| match s.entities.get(e).map(|e| e.kind) {
        Some(EntityKind::Line { a, b }) | Some(EntityKind::Arc { start: a, end: b, .. }) => vec![a, b],
        _ => vec![],
    };
    let other = ends(e2);
    ends(e1).into_iter().find(|p| other.contains(p))
}

/// Residual equations for one constraint.
fn residuals(c: &Constraint, ctx: &Ctx, out: &mut Vec<f64>) {
    use Constraint::*;
    match c {
        Coincident(a, b) => {
            let d = ctx.p(*a) - ctx.p(*b);
            out.push(d.x);
            out.push(d.y);
        }
        Horizontal(e) => {
            if let Some((a, b)) = ctx.line(*e) {
                out.push((a.y - b.y) * ctx.grown(*e, a, b));
            }
        }
        Vertical(e) => {
            if let Some((a, b)) = ctx.line(*e) {
                out.push((a.x - b.x) * ctx.grown(*e, a, b));
            }
        }
        HorizontalPoints(a, b) => out.push(ctx.p(*a).y - ctx.p(*b).y),
        VerticalPoints(a, b) => out.push(ctx.p(*a).x - ctx.p(*b).x),
        Parallel(l1, l2) => {
            if let (Some((a, b)), Some((c, d))) = (ctx.line(*l1), ctx.line(*l2)) {
                out.push(norm_cross(b - a, d - c) * 10.0);
            }
        }
        Perpendicular(l1, l2) => {
            if let (Some((a, b)), Some((c, d))) = (ctx.line(*l1), ctx.line(*l2)) {
                out.push(norm_dot(b - a, d - c) * 10.0);
            }
        }
        Collinear(l1, l2) => {
            if let (Some((a, b)), Some((c, d))) = (ctx.line(*l1), ctx.line(*l2)) {
                out.push(point_line_distance(c, a, b));
                out.push(point_line_distance(d, a, b));
            }
        }
        Equal(e1, e2) => {
            if let (Some((a, b)), Some((c, d))) = (ctx.line(*e1), ctx.line(*e2)) {
                out.push(a.distance(b) - c.distance(d));
            } else {
                out.push(ctx.r(*e1) - ctx.r(*e2));
            }
        }
        Tangent(e1, e2) if shared_end(ctx.s, *e1, *e2).is_some() => {
            // Joined end to end: compare directions at the joint. Comparing
            // distances here would be singular (the joint could slide).
            let t = ctx.p(shared_end(ctx.s, *e1, *e2).unwrap());
            out.push(
                10.0 * match (ctx.line(*e1), ctx.line(*e2), ctx.center(*e1), ctx.center(*e2)) {
                    (Some((a, b)), _, _, Some(c)) | (_, Some((a, b)), Some(c), _) => norm_dot(b - a, t - c),
                    (_, _, Some(c1), Some(c2)) => norm_cross(t - c1, t - c2),
                    _ => 0.0,
                },
            );
        }
        Symmetric(p, q, l) => {
            if let Some((a, b)) = ctx.line(*l) {
                let (p, q) = (ctx.p(*p), ctx.p(*q));
                out.push(point_line_distance((p + q) * 0.5, a, b));
                out.push((q - p).dot((b - a).normalize_or_zero()));
            }
        }
        Offset { items, value } => {
            for i in items {
                match *i {
                    OffsetItem::Line { src, p, sign } => {
                        if let Some((a, b)) = ctx.line(src) {
                            out.push(point_line_distance(ctx.p(p), a, b) - sign * value);
                        }
                    }
                    OffsetItem::Round { src, dst, sign } => {
                        if let (Some(c), Some(k)) = (ctx.center(src), ctx.center(dst)) {
                            out.extend([c.x - k.x, c.y - k.y, ctx.r(dst) - ctx.r(src) - sign * value]);
                        }
                    }
                    OffsetItem::Gap { src, dst, sign } => out.push(ctx.r(dst) - ctx.r(src) - sign * value),
                    OffsetItem::Foot { src, src_p, p } => {
                        if let Some((a, b)) = ctx.line(src) {
                            out.push((ctx.p(p) - ctx.p(src_p)).dot((b - a).normalize_or_zero()));
                        }
                    }
                    OffsetItem::Radial { src, src_p, p } => {
                        if let Some(c) = ctx.center(src) {
                            out.push(norm_cross(ctx.p(src_p) - c, ctx.p(p) - c) * 10.0);
                        }
                    }
                }
            }
        }
        Tangent(e1, e2) => {
            let (l, circ) = if ctx.line(*e1).is_some() { (Some(*e1), *e2) } else if ctx.line(*e2).is_some() { (Some(*e2), *e1) } else { (None, *e2) };
            match l {
                Some(l) => {
                    let (a, b) = ctx.line(l).unwrap();
                    if let Some(c) = ctx.center(circ) {
                        out.push(point_line_distance(c, a, b).abs() - ctx.r(circ));
                    }
                }
                None => {
                    if let (Some(c1), Some(c2)) = (ctx.center(*e1), ctx.center(*e2)) {
                        let d = c1.distance(c2);
                        let (r1, r2) = (ctx.r(*e1), ctx.r(*e2));
                        let ext = d - (r1 + r2);
                        let int = d - (r1 - r2).abs();
                        out.push(if ext.abs() < int.abs() { ext } else { int });
                    }
                }
            }
        }
        Concentric(e1, e2) => {
            if let (Some(c1), Some(c2)) = (ctx.center(*e1), ctx.center(*e2)) {
                out.push(c1.x - c2.x);
                out.push(c1.y - c2.y);
            }
        }
        Midpoint(p, l) => {
            if let Some((a, b)) = ctx.line(*l) {
                let d = ctx.p(*p) - (a + b) * 0.5;
                out.push(d.x);
                out.push(d.y);
            }
        }
        Between(m, a, b) => {
            let d = ctx.p(*m) - (ctx.p(*a) + ctx.p(*b)) * 0.5;
            out.extend([d.x, d.y]);
        }
        PointOnLine(p, l) => {
            if let Some((a, b)) = ctx.line(*l) {
                out.push(point_line_distance(ctx.p(*p), a, b));
            }
        }
        PointOnCircle(p, e) => {
            if let Some(c) = ctx.center(*e) {
                out.push(ctx.p(*p).distance(c) - ctx.r(*e));
            }
        }
        FixPoint(p, at) => {
            let d = ctx.p(*p) - *at;
            out.push(d.x);
            out.push(d.y);
        }
        Distance { a, b, value, orient } => {
            let d = ctx.p(*b) - ctx.p(*a);
            out.push(match orient {
                DistOrient::Aligned => d.length() - value,
                DistOrient::Horizontal => d.x.abs() - value,
                DistOrient::Vertical => d.y.abs() - value,
            });
        }
        PointLineDistance { p, line, value } => {
            if let Some((a, b)) = ctx.line(*line) {
                out.push(point_line_distance(ctx.p(*p), a, b).abs() - value);
            }
        }
        Diameter { e, value } => out.push(2.0 * ctx.r(*e) - value),
        Radius { e, value } => out.push(ctx.r(*e) - value),
        Angle { l1, l2, value, flip } => {
            if let (Some((a, b)), Some((c, d))) = (ctx.line(*l1), ctx.line(*l2)) {
                let (u, v) = (if *flip { a - b } else { b - a }, d - c);
                out.push(wrap_angle(u.perp_dot(v).atan2(u.dot(v)) - value) * 10.0);
            }
        }
    }
}

/// Where residual equations come from, in the order they are written.
#[derive(Clone, Copy, PartialEq)]
enum Src {
    /// A relation (index into the sketch's constraints).
    C(usize),
    /// An ellipse's axes are square.
    Ellipse(usize),
    /// An arc's ends are as far from its centre.
    Arc(usize),
    /// The mouse pulling a point (index into the drag list).
    Drag(usize),
    /// A line or a round one would rather keep its size (only while the
    /// solver goes in small steps).
    Size(usize),
}

fn sources(s: &Sketch, drags: usize) -> Vec<Src> {
    let mut v: Vec<Src> = s.live_constraints().filter(|(_, c)| !c.driven).map(|(ci, _)| Src::C(ci)).collect();
    for (i, e) in s.live_entities() {
        match e.kind {
            EntityKind::Ellipse { .. } => v.push(Src::Ellipse(i)),
            EntityKind::Arc { .. } => v.push(Src::Arc(i)),
            _ => {}
        }
    }
    v.extend((0..drags).map(Src::Drag));
    v
}

/// The equations of one source; the owner of each (the constraint's index,
/// `usize::MAX` for implicit ones, `usize::MAX - 1` for the mouse).
fn eval_src(ctx: &Ctx, src: Src, drag: &[(usize, DVec2)], out: &mut Vec<f64>) -> usize {
    match src {
        Src::C(ci) => {
            residuals(&ctx.s.constraints[ci].kind, ctx, out);
            ci
        }
        Src::Ellipse(e) => {
            if let EntityKind::Ellipse { center, a, b } = ctx.s.entities[e].kind {
                let c = ctx.p(center);
                out.push(norm_dot(ctx.p(a) - c, ctx.p(b) - c) * 10.0);
            }
            usize::MAX
        }
        Src::Arc(e) => {
            if let EntityKind::Arc { center, start, end } = ctx.s.entities[e].kind {
                let c = ctx.p(center);
                out.push(ctx.p(end).distance(c) - ctx.p(start).distance(c));
            }
            usize::MAX
        }
        Src::Size(e) => {
            let was = ctx.s.line_points(e).map(|(a, b)| ctx.s.p(a).distance(ctx.s.p(b))).or_else(|| ctx.s.radius(e));
            let now = ctx.line(e).map_or_else(|| ctx.r(e), |(a, b)| a.distance(b));
            if let Some(was) = was.filter(|w| *w > 1e-6) {
                out.push(0.2 * was * (now.abs().max(1e-9) / was).ln());
            }
            usize::MAX
        }
        Src::Drag(k) => {
            let (p, target) = drag[k];
            // Light weight: relations come first, the mouse second.
            let d = (ctx.p(p) - target) * 0.1;
            out.push(d.x);
            out.push(d.y);
            usize::MAX - 1
        }
    }
}

/// The residuals of these sources; `owners[i]` is the owner of equation `i`.
fn eval(s: &Sketch, sys: &System, x: &[f64], drag: &[(usize, DVec2)], srcs: &[Src], owners: Option<&mut Vec<usize>>) -> Vec<f64> {
    let ctx = Ctx { s, sys, x, seen: None, turn: matches!(srcs.last(), Some(Src::Size(_))) };
    let mut out = vec![];
    let mut own = vec![];
    for &src in srcs {
        let before = out.len();
        let o = eval_src(&ctx, src, drag, &mut out);
        own.extend(std::iter::repeat_n(o, out.len() - before));
    }
    if let Some(o) = owners {
        *o = own;
    }
    out
}

/// What one source reads: its unknowns (indices into `sys.vars`), and how
/// many equations it gives.
fn deps(s: &Sketch, sys: &System, x: &[f64], drag: &[(usize, DVec2)], src: Src, turn: bool) -> (Vec<usize>, usize) {
    let seen = RefCell::new(vec![]);
    let ctx = Ctx { s, sys, x, seen: Some(&seen), turn };
    let mut out = vec![];
    eval_src(&ctx, src, drag, &mut out);
    let mut v = seen.into_inner();
    v.sort_unstable();
    v.dedup();
    (v, out.len())
}

/// How the Jacobian of some sources is taken: which equations each unknown
/// is in, and groups (colours) of unknowns that share no equation, so each
/// group is nudged at once. The derivatives come out exactly as nudging the
/// unknowns one by one: an equation sees only the one of its own.
struct Plan {
    srcs: Vec<Src>,
    /// Equations each unknown is in.
    rows_of: Vec<Vec<usize>>,
    colors: Vec<Vec<usize>>,
}

impl Plan {
    fn new(s: &Sketch, sys: &System, x: &[f64], drag: &[(usize, DVec2)], srcs: Vec<Src>) -> Self {
        let n = x.len();
        let mut rows_of: Vec<Vec<usize>> = vec![vec![]; n];
        let mut row_vars: Vec<Vec<usize>> = vec![];
        let turn = matches!(srcs.last(), Some(Src::Size(_)));
        for &src in &srcs {
            let (d, rows) = deps(s, sys, x, drag, src, turn);
            for _ in 0..rows {
                for &k in &d {
                    rows_of[k].push(row_vars.len());
                }
                row_vars.push(d.clone());
            }
        }
        // Greedy colouring: an unknown takes the first colour no unknown
        // sharing an equation with it has.
        let mut color = vec![usize::MAX; n];
        let mut colors: Vec<Vec<usize>> = vec![];
        for k in 0..n {
            let mut taken: Vec<usize> = rows_of[k].iter().flat_map(|&i| row_vars[i].iter()).map(|&o| color[o]).filter(|&c| c != usize::MAX).collect();
            taken.sort_unstable();
            taken.dedup();
            let c = (0..).find(|c| taken.binary_search(c).is_err()).unwrap_or(0);
            color[k] = c;
            if c == colors.len() {
                colors.push(vec![]);
            }
            colors[c].push(k);
        }
        Plan { srcs, rows_of, colors }
    }
}

fn jacobian(s: &Sketch, sys: &System, x: &[f64], drag: &[(usize, DVec2)], plan: &Plan, m: usize) -> Vec<Vec<f64>> {
    let n = x.len();
    let mut j = vec![vec![0.0; n]; m];
    let mut xp = x.to_vec();
    let h: Vec<f64> = x.iter().map(|v| 1e-6 * v.abs().max(1.0)).collect();
    for group in &plan.colors {
        for &k in group {
            xp[k] = x[k] + h[k];
        }
        let rp = eval(s, sys, &xp, drag, &plan.srcs, None);
        for &k in group {
            xp[k] = x[k] - h[k];
        }
        let rm = eval(s, sys, &xp, drag, &plan.srcs, None);
        for &k in group {
            xp[k] = x[k];
            for &i in &plan.rows_of[k] {
                j[i][k] = (rp[i] - rm[i]) / (2.0 * h[k]);
            }
        }
    }
    j
}

fn norm2(r: &[f64]) -> f64 {
    r.iter().map(|v| v * v).sum()
}

/// Solve the dense system `a y = b` with partial pivoting.
fn lin_solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let piv = (col..n).max_by(|&i, &k| a[i][col].abs().total_cmp(&a[k][col].abs()))?;
        if a[piv][col].abs() < 1e-300 {
            return None;
        }
        a.swap(col, piv);
        b.swap(col, piv);
        // Only the pivot row's nonzero entries change the rows below: the
        // others would take away exact zeros.
        let nz: Vec<usize> = (col..n).filter(|&k| a[col][k] != 0.0).collect();
        let (top, below) = a.split_at_mut(col + 1);
        let p = &top[col];
        for (i, r) in below.iter_mut().enumerate() {
            let f = r[col] / p[col];
            if f != 0.0 {
                for &k in &nz {
                    r[k] -= f * p[k];
                }
                b[col + 1 + i] -= f * b[col];
            }
        }
    }
    let mut y = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = b[i];
        for k in i + 1..n {
            s -= a[i][k] * y[k];
        }
        y[i] = s / a[i][i];
    }
    Some(y)
}

/// What has a size: the ends of lines and of radii (as places in the
/// unknowns, or fixed), and radii that are unknowns.
struct Sizes {
    spans: Vec<[Result<usize, f64>; 4]>,
    radii: Vec<usize>,
}

impl Sizes {
    fn new(s: &Sketch, sys: &System) -> Self {
        let place = |p: usize| {
            let at = s.points[p].pos;
            [sys.px.get(&p).copied().ok_or(at.x), sys.py.get(&p).copied().ok_or(at.y)]
        };
        let mut spans = vec![];
        for (_, e) in s.live_entities() {
            let (a, b) = match e.kind {
                EntityKind::Line { a, b } => (a, b),
                EntityKind::Arc { center, start, .. } => (center, start),
                _ => continue,
            };
            let ([ax, ay], [bx, by]) = (place(a), place(b));
            if [ax, ay, bx, by].iter().any(|v| v.is_ok()) {
                spans.push([ax, ay, bx, by]);
            }
        }
        let mut radii: Vec<usize> = sys.pr.values().copied().collect();
        radii.sort_unstable();
        Sizes { spans, radii }
    }

    fn span(&self, i: usize, x: &[f64]) -> DVec2 {
        let [ax, ay, bx, by] = self.spans[i].map(|v| v.map_or_else(|at| at, |k| x[k]));
        DVec2::new(bx - ax, by - ay)
    }

    /// The part of a step after which nothing has turned, grown or shrunk by
    /// more than a third.
    fn part(&self, x: &[f64], to: &[f64]) -> f64 {
        let spans = (0..self.spans.len()).map(|i| {
            let was = self.span(i, x);
            (was.length(), self.span(i, to).distance(was))
        });
        let radii = self.radii.iter().map(|&k| (x[k].abs(), (to[k] - x[k]).abs()));
        spans.chain(radii).filter(|(size, _)| *size > 1e-9).fold(1.0, |t, (size, by)| if by * t > size / 3.0 { size / 3.0 / by } else { t })
    }

    /// Something shrank to nothing.
    fn gone(&self, x: &[f64], to: &[f64]) -> bool {
        let none = |was: f64, now: f64| was > 1e-6 && now < 1e-3 * was;
        (0..self.spans.len()).any(|i| none(self.span(i, x).length(), self.span(i, to).length())) || self.radii.iter().any(|&k| none(x[k], to[k]))
    }
}

/// How far the unknowns are from where they were, and how wide they lie.
fn moved(x: &[f64], to: &[f64]) -> f64 {
    x.iter().zip(to).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)
}

fn width(x: &[f64]) -> f64 {
    let (lo, hi) = x.iter().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    (hi - lo).max(1.0)
}

/// Solve from `x`. Full steps are quick and right for what is near; from far
/// off they may shrink a line to nothing, or throw it away. Then small
/// steps are tried as well, and the better of the two is kept.
fn lm(s: &Sketch, sys: &System, x: &mut Vec<f64>, plan: &Plan) -> f64 {
    let from = x.clone();
    let cost = descend(s, sys, x, &[], plan, None);
    if from.is_empty() {
        return cost;
    }
    let met = cost < 1e-12;
    let far = moved(&from, x);
    if met && far < 1e-6 {
        return cost;
    }
    let sizes = Sizes::new(s, sys);
    let gone = sizes.gone(&from, x);
    if met && !gone && far < 3.0 * width(&from) {
        return cost;
    }
    // Held loosely to the sizes there were, then without that.
    let mut srcs = plan.srcs.clone();
    srcs.extend(s.live_entities().filter(|(e, _)| !deps(s, sys, &from, &[], Src::Size(*e), false).0.is_empty()).map(|(e, _)| Src::Size(e)));
    let loose = Plan::new(s, sys, &from, &[], srcs);
    let small = 0.03 * width(&from);
    // (Not for the largest, where one try takes long.)
    let nudges = if from.len() > 150 { &[0.0][..] } else { &[0.0, small, -small][..] };
    for &nudge in nudges {
        // A line exactly across the way it is to have turns no more to one
        // side than to the other: moved a little, it does.
        let mut y: Vec<f64> = from.iter().enumerate().map(|(k, v)| v + nudge * (k as f64 * 2.4).sin()).collect();
        descend(s, sys, &mut y, &[], &loose, Some(&sizes));
        let c = descend(s, sys, &mut y, &[], plan, Some(&sizes));
        let better = !met || gone || moved(&from, &y) < far;
        if c < 1e-12 && better && !sizes.gone(&from, &y) {
            *x = y;
            return c;
        }
        if met && !gone {
            break;
        }
    }
    cost
}

fn descend(s: &Sketch, sys: &System, x: &mut Vec<f64>, drag: &[(usize, DVec2)], plan: &Plan, gentle: Option<&Sizes>) -> f64 {
    let mut r = eval(s, sys, x, drag, &plan.srcs, None);
    let m = r.len();
    let n = x.len();
    if m == 0 || n == 0 {
        return norm2(&r);
    }
    let mut lambda = 1e-10;
    let mut cost = norm2(&r);
    for _ in 0..100 {
        if cost < 1e-20 {
            break;
        }
        let j = jacobian(s, sys, x, drag, plan, m);
        // A = J Jᵀ (m×m), over the unknowns each row has: the terms left
        // out are exact zeros, so the sums are as over every unknown.
        let nz: Vec<Vec<usize>> = j.iter().map(|row| (0..n).filter(|&k| row[k] != 0.0).collect()).collect();
        let mut jjt = vec![vec![0.0; m]; m];
        for a in 0..m {
            for b in a..m {
                let v: f64 = nz[a].iter().map(|&k| j[a][k] * j[b][k]).sum();
                jjt[a][b] = v;
                jjt[b][a] = v;
            }
        }
        let mut improved = false;
        let start = cost;
        for _ in 0..12 {
            let mut a = jjt.clone();
            for (i, row) in a.iter_mut().enumerate() {
                row[i] += lambda * (1.0 + jjt[i][i]);
            }
            let Some(y) = lin_solve(a, r.clone()) else {
                lambda *= 10.0;
                continue;
            };
            let mut xn: Vec<f64> = (0..n).map(|k| x[k] - (0..m).map(|i| j[i][k] * y[i]).sum::<f64>()).collect();
            if let Some(sizes) = gentle {
                let t = sizes.part(x, &xn);
                xn.iter_mut().zip(x.iter()).for_each(|(b, a)| *b = a + (*b - a) * t);
            }
            let rn = eval(s, sys, &xn, drag, &plan.srcs, None);
            let cn = norm2(&rn);
            if cn < cost {
                *x = xn;
                r = rn;
                cost = cn;
                lambda = (lambda * 0.2).max(1e-14);
                improved = true;
                break;
            }
            lambda *= 10.0;
        }
        // A drag that cannot be met exactly stops improving; don't grind on.
        if !improved || (!drag.is_empty() && start - cost <= 1e-7 * start) {
            break;
        }
    }
    cost
}

/// Row-reduce `j`; returns pivot columns too, and the smallest pivot.
fn rref(mut j: Vec<Vec<f64>>, n: usize) -> (Vec<Vec<f64>>, Vec<usize>, f64) {
    let m = j.len();
    let mut least = f64::MAX;
    let mut pivots = vec![];
    let mut row = 0;
    for col in 0..n {
        if row >= m {
            break;
        }
        let piv = (row..m).max_by(|&a, &b| j[a][col].abs().total_cmp(&j[b][col].abs())).unwrap();
        if j[piv][col].abs() < 1e-7 {
            continue;
        }
        j.swap(row, piv);
        let d = j[row][col];
        least = least.min(d.abs());
        for k in 0..n {
            j[row][k] /= d;
        }
        // Only the pivot row's nonzero entries change the other rows: the
        // others would take away exact zeros. A long chain of geometry has
        // a few in each row, so this is no longer cubic in its size.
        let nz: Vec<usize> = (0..n).filter(|&k| j[row][k] != 0.0).collect();
        let (above, rest) = j.split_at_mut(row);
        let (p, below) = rest.split_first_mut().expect("pivot row");
        for r in above.iter_mut().chain(below.iter_mut()) {
            let f = r[col];
            if f != 0.0 {
                for &k in &nz {
                    r[k] -= f * p[k];
                }
            }
        }
        pivots.push(col);
        row += 1;
    }
    (j, pivots, least)
}

/// Unknowns that share equations, and those equations: a sketch falls into
/// such pieces wherever nothing ties one group of geometry to another, and
/// each piece is solved by itself.
struct Piece {
    /// Indices into the whole system's unknowns.
    vars: Vec<usize>,
    srcs: Vec<Src>,
}

/// `whole`: the unknowns of a line, or of a radius, stay in one piece too, so
/// that it can be turned.
fn pieces(s: &Sketch, sys: &System, x: &[f64], drag: &[(usize, DVec2)], srcs: &[Src], whole: bool) -> (Vec<Piece>, Vec<Src>) {
    let n = x.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut k: usize) -> usize {
        while p[k] != k {
            p[k] = p[p[k]];
            k = p[k];
        }
        k
    }
    let reads: Vec<Vec<usize>> = srcs.iter().map(|&src| deps(s, sys, x, drag, src, false).0).collect();
    let sizes: Vec<Vec<usize>> = if whole { s.live_entities().map(|(e, _)| deps(s, sys, x, drag, Src::Size(e), false).0).collect() } else { vec![] };
    for d in reads.iter().chain(&sizes) {
        for w in d.windows(2) {
            let (a, b) = (root(&mut parent, w[0]), root(&mut parent, w[1]));
            if a != b {
                parent[a.max(b)] = a.min(b);
            }
        }
    }
    // Pieces in the order of their first unknown; sources keep their order.
    let mut index: HashMap<usize, usize> = HashMap::new();
    let mut out: Vec<Piece> = vec![];
    let mut constant = vec![];
    for (&src, d) in srcs.iter().zip(&reads) {
        let Some(&k) = d.first() else {
            constant.push(src);
            continue;
        };
        let r = root(&mut parent, k);
        let i = *index.entry(r).or_insert_with(|| {
            out.push(Piece { vars: vec![], srcs: vec![] });
            out.len() - 1
        });
        out[i].srcs.push(src);
    }
    for k in 0..n {
        let r = root(&mut parent, k);
        if let Some(&i) = index.get(&r) {
            out[i].vars.push(k);
        }
    }
    (out, constant)
}

/// Rows made square to each other, one by one, to see which of them say
/// nothing new.
#[derive(Default)]
struct Basis {
    rows: Vec<Vec<f64>>,
}

impl Basis {
    /// Adds a row; an error when the rows there are give it already. The last
    /// `extra` columns go along but do not count: what is left in them then
    /// tells whether the row agrees with the others in those too.
    fn add(&mut self, mut v: Vec<f64>, extra: usize) -> Result<(), Vec<f64>> {
        let n = v.len() - extra;
        let size = |v: &[f64]| v[..n].iter().map(|a| a * a).sum::<f64>().sqrt();
        let n0 = size(&v);
        // Twice, against the rounding of the first time.
        for _ in 0..2 {
            for b in &self.rows {
                let d: f64 = v[..n].iter().zip(b).map(|(a, c)| a * c).sum();
                if d != 0.0 {
                    for (a, c) in v.iter_mut().zip(b) {
                        *a -= d * c;
                    }
                }
            }
        }
        let n1 = size(&v);
        if n1 <= 1e-6 * n0.max(1e-12) {
            return Err(v[n..].to_vec());
        }
        self.rows.push(v.into_iter().map(|a| a / n1).collect());
        Ok(())
    }
}

/// How each equation of a dimension changes with its value.
fn by_value(s: &Sketch, sys: &System, x: &[f64], c: usize) -> Vec<f64> {
    let ctx = Ctx { s, sys, x, seen: None, turn: false };
    let at = |by: f64| {
        let mut kind = s.constraints[c].kind.clone();
        if let Constraint::Offset { value, .. } = &mut kind {
            *value += by;
        }
        let mut out = vec![];
        residuals(&kind, &ctx, &mut out);
        out
    };
    let now = at(0.0);
    if matches!(s.constraints[c].kind, Constraint::Offset { .. }) { at(1.0).iter().zip(&now).map(|(a, b)| a - b).collect() } else { vec![1.0; now.len()] }
}

/// The dimensions whose value the relations and the other dimensions give
/// already. Relations go first: the one to blame is a dimension, for only a
/// value can come to disagree.
fn overdone(s: &Sketch, sys: &System, x: &[f64], j: &[Vec<f64>], owners: &[usize]) -> Vec<usize> {
    let dim = |o: usize| s.constraints.get(o).is_some_and(|c| c.kind.is_dimension());
    let mut basis = Basis::default();
    for (row, &o) in j.iter().zip(owners) {
        if !dim(o) {
            let _ = basis.add(row.clone(), 0);
        }
    }
    let mut dims: Vec<usize> = owners.iter().copied().filter(|&o| dim(o)).collect();
    dims.sort_unstable();
    dims.dedup();
    let mut out = vec![];
    for d in dims {
        // The value as one more unknown of its own: where the equations
        // follow from the others but the value is still in them, it is one
        // the others give.
        basis.rows.iter_mut().for_each(|r| r.push(0.0));
        let by = by_value(s, sys, x, d);
        let rows = j.iter().zip(owners).filter(|(_, o)| **o == d).map(|(r, _)| r);
        for (row, v) in rows.zip(by) {
            let mut row = row.clone();
            row.push(v);
            if basis.add(row, 1).is_err_and(|left| left[0].abs() > 1e-4) && !out.contains(&d) {
                out.push(d);
            }
        }
        basis.rows.iter_mut().for_each(|r| {
            r.pop();
        });
    }
    out
}

/// The rank of one piece's equations and its unknowns still free (local
/// indices). `bad` gets what is unmet and the dimensions too many;
/// `repeated` all that say what the ones before them say.
fn definition(s: &Sketch, sys: &System, x: &[f64], plan: &Plan, bad: &mut Vec<usize>, repeated: &mut Vec<usize>) -> (usize, Vec<usize>) {
    let mut owners = vec![];
    let r = eval(s, sys, x, &[], &plan.srcs, Some(&mut owners));
    let (n, m) = (x.len(), r.len());
    for (i, v) in r.iter().enumerate() {
        if v.abs() > 1e-6 && owners[i] < usize::MAX - 1 && !bad.contains(&owners[i]) {
            bad.push(owners[i]);
        }
    }
    if n == 0 {
        return (0, vec![]);
    }
    if m == 0 {
        return (0, (0..n).collect());
    }
    let j = jacobian(s, sys, x, &[], plan, m);
    let (mut red, mut pivots, least) = rref(j.clone(), n);
    // (A tiny pivot may be rounding, of a row that adds nothing.)
    if pivots.len() < m || least < 1e-4 {
        let mut basis = Basis::default();
        let mut again = false;
        for (row, &o) in j.iter().zip(&owners) {
            if basis.add(row.clone(), 0).is_err() {
                again = true;
                if o < usize::MAX - 1 && !repeated.contains(&o) {
                    repeated.push(o);
                }
            }
        }
        if again {
            for d in overdone(s, sys, x, &j, &owners) {
                if !bad.contains(&d) {
                    bad.push(d);
                }
            }
        }
        // Without the rows that add nothing, whose rounding could pass for
        // something held.
        (red, pivots, _) = rref(basis.rows, n);
    }
    // Null-space basis: one vector per free column.
    let mut is_pivot = vec![false; n];
    pivots.iter().for_each(|&c| is_pivot[c] = true);
    let mut undetermined: Vec<bool> = is_pivot.iter().map(|p| !p).collect();
    for f in (0..n).filter(|&f| !is_pivot[f]) {
        for (row, &pc) in pivots.iter().enumerate() {
            if red[row][f].abs() > 1e-7 {
                undetermined[pc] = true;
            }
        }
    }
    (pivots.len(), (0..n).filter(|&k| undetermined[k]).collect())
}

pub fn solve(s: &mut Sketch, drag: &[(usize, DVec2)]) -> SolveReport {
    let sys = System::build(s);
    let x0 = sys.read(s);
    let mut x = x0.clone();
    let srcs = sources(s, drag.len());
    let (pieces, constant) = pieces(s, &sys, &x0, drag, &srcs, false);

    struct Solved {
        sys: System,
        plan: Plan,
    }
    let mut solved = vec![];
    let mut cost = 0.0;
    for piece in &pieces {
        let sub = sys.subset(&piece.vars);
        let p0: Vec<f64> = piece.vars.iter().map(|&k| x0[k]).collect();
        let still: Vec<Src> = piece.srcs.iter().copied().filter(|s| !matches!(s, Src::Drag(_))).collect();
        let plan = Plan::new(s, &sub, &p0, &[], still);
        let mut p = p0.clone();
        let c = if piece.srcs.iter().any(|s| matches!(s, Src::Drag(_))) {
            let pulled = Plan::new(s, &sub, &p0, drag, piece.srcs.clone());
            descend(s, &sub, &mut p, drag, &pulled, None);
            // The mouse may ask for what the relations forbid. Keep the part
            // they allow: settle onto them from the compromise just found.
            let c = descend(s, &sub, &mut p, &[], &plan, None);
            if c > 1e-12 {
                p = p0.clone();
                descend(s, &sub, &mut p, &[], &plan, None)
            } else {
                c
            }
        } else {
            descend(s, &sub, &mut p, &[], &plan, None)
        };
        cost += c;
        for (&k, v) in piece.vars.iter().zip(&p) {
            x[k] = *v;
        }
        solved.push(Solved { sys: sub, plan });
    }
    // Equations of nothing that moves: as they are.
    let still: Vec<Src> = constant.iter().copied().filter(|s| !matches!(s, Src::Drag(_))).collect();
    cost += norm2(&eval(s, &sys, &x0, &[], &still, None));
    // Unmet, thrown away or shrunk to nothing: once more, with more care.
    if drag.is_empty() && (1..=600).contains(&x.len()) && norm2(&eval(s, &sys, &x0, &[], &still, None)) < 1e-12 {
        let poor = |x: &[f64]| Sizes::new(s, &sys).gone(&x0, x) || moved(&x0, x) >= 3.0 * width(&x0);
        if cost >= 1e-12 || poor(&x) {
            let (mut y, mut c) = (x0.clone(), 0.0);
            for piece in self::pieces(s, &sys, &x0, &[], &srcs, true).0 {
                let sub = sys.subset(&piece.vars);
                let mut p: Vec<f64> = piece.vars.iter().map(|&k| x0[k]).collect();
                let plan = Plan::new(s, &sub, &p, &[], piece.srcs);
                c += lm(s, &sub, &mut p, &plan);
                for (&k, v) in piece.vars.iter().zip(&p) {
                    y[k] = *v;
                }
            }
            if c < 1e-12 {
                (x, cost) = (y, c);
            }
        }
    }
    let converged = cost < 1e-12;
    if !converged {
        // Keep the user's geometry rather than a half-solved mess.
        x = x0.clone();
    }
    sys.write(s, &x);

    // ---- definition analysis, piece by piece ----
    let mut bad = vec![];
    let mut repeated = vec![];
    let mut rank = 0;
    let mut free_vars: Vec<usize> = vec![];
    for (piece, sv) in pieces.iter().zip(&solved) {
        let p: Vec<f64> = piece.vars.iter().map(|&k| x[k]).collect();
        let (r, free) = definition(s, &sv.sys, &p, &sv.plan, &mut bad, &mut repeated);
        rank += r;
        free_vars.extend(free.into_iter().map(|k| piece.vars[k]));
    }
    // Unknowns in no equation are free.
    let mut held = vec![false; x.len()];
    for piece in &pieces {
        for &k in &piece.vars {
            held[k] = true;
        }
    }
    free_vars.extend((0..x.len()).filter(|&k| !held[k]));
    // Equations of fixed geometry only: wrong when unmet, and a value there
    // is one too many. (With nothing free at all a dimension may stay.)
    let mut owners = vec![];
    let r = eval(s, &sys, &x, &[], &still, Some(&mut owners));
    for (v, &o) in r.iter().zip(&owners) {
        if o >= usize::MAX - 1 {
            continue;
        }
        let dim = s.constraints[o].kind.is_dimension();
        if (v.abs() > 1e-6 || dim && !x.is_empty()) && !bad.contains(&o) {
            bad.push(o);
        }
        if !repeated.contains(&o) {
            repeated.push(o);
        }
    }

    let mut point_defined = vec![true; s.points.len()];
    let mut radius_defined = vec![true; s.entities.len()];
    for &k in &free_vars {
        match sys.vars[k] {
            Var::X(i) | Var::Y(i) => point_defined[i] = false,
            Var::R(i) => radius_defined[i] = false,
        }
    }
    let dof = x.len() - rank;
    let state = if !converged || !bad.is_empty() {
        DefinitionState::OverDefined
    } else if dof == 0 {
        DefinitionState::FullyDefined
    } else {
        DefinitionState::UnderDefined
    };
    SolveReport { converged: converged && bad.is_empty(), state, point_defined, radius_defined, bad_constraints: bad, repeated, dof }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch::*;

    fn rect(s: &mut Sketch, w: f64, h: f64) -> [usize; 4] {
        let p0 = ORIGIN;
        let p1 = s.add_point(DVec2::new(w, 0.1));
        let p2 = s.add_point(DVec2::new(w + 0.3, h));
        let p3 = s.add_point(DVec2::new(-0.2, h));
        let l0 = s.add_line(p0, p1, false);
        let l1 = s.add_line(p1, p2, false);
        let l2 = s.add_line(p2, p3, false);
        let l3 = s.add_line(p3, p0, false);
        s.add_constraint(Constraint::Horizontal(l0), DVec2::ZERO);
        s.add_constraint(Constraint::Horizontal(l2), DVec2::ZERO);
        s.add_constraint(Constraint::Vertical(l1), DVec2::ZERO);
        s.add_constraint(Constraint::Vertical(l3), DVec2::ZERO);
        [l0, l1, l2, l3]
    }

    #[test]
    fn rectangle_becomes_fully_defined() {
        let mut s = Sketch::new();
        let [l0, l1, ..] = rect(&mut s, 10.0, 5.0);
        assert!(s.solve());
        assert_eq!(s.state(), DefinitionState::UnderDefined);
        assert_eq!(s.report.dof, 2);
        let (a, b) = s.line_points(l0).unwrap();
        s.add_constraint(Constraint::Distance { a, b, value: 40.0, orient: DistOrient::Aligned }, DVec2::ZERO);
        let (a, b) = s.line_points(l1).unwrap();
        s.add_constraint(Constraint::Distance { a, b, value: 20.0, orient: DistOrient::Aligned }, DVec2::ZERO);
        assert!(s.solve());
        assert_eq!(s.state(), DefinitionState::FullyDefined);
        assert!((s.p(2) - DVec2::new(40.0, 20.0)).length() < 1e-6, "{:?}", s.p(2));
    }

    #[test]
    fn a_relation_said_twice_is_fine_and_a_value_is_not() {
        let mut s = Sketch::new();
        let [l0, _, l2, _] = rect(&mut s, 10.0, 5.0);
        let c = s.add_constraint(Constraint::Parallel(l0, l2), DVec2::ZERO);
        assert!(s.solve());
        assert_eq!((s.state(), s.report.dof), (DefinitionState::UnderDefined, 2));
        assert_eq!(s.report.repeated, vec![c]);
        // Both long sides dimensioned: the second value is one too many.
        let long = |s: &mut Sketch, l: usize| {
            let (a, b) = s.line_points(l).unwrap();
            let value = s.p(a).distance(s.p(b));
            s.add_constraint(Constraint::Distance { a, b, value, orient: DistOrient::Aligned }, DVec2::ZERO)
        };
        long(&mut s, l0);
        assert!(s.solve());
        let twice = long(&mut s, l2);
        s.solve();
        assert_eq!((s.state(), &s.report.bad_constraints), (DefinitionState::OverDefined, &vec![twice]));
        s.delete_constraint(twice);
        // An angle that the relations give is one too many as well, though
        // it was there before them.
        let mut s = Sketch::new();
        let (a, b, c) = (s.add_point(DVec2::new(1.0, 1.0)), s.add_point(DVec2::new(9.0, 1.0)), s.add_point(DVec2::new(9.0, 6.0)));
        let (h, v) = (s.add_line(a, b, false), s.add_line(b, c, false));
        let angle = s.add_constraint(Constraint::Angle { l1: h, l2: v, value: std::f64::consts::FRAC_PI_2, flip: false }, DVec2::ZERO);
        assert!(s.solve());
        s.add_constraint(Constraint::Perpendicular(h, v), DVec2::ZERO);
        s.solve();
        assert_eq!(s.report.bad_constraints, vec![angle]);
    }

    #[test]
    fn circle_diameter() {
        let mut s = Sketch::new();
        let c = s.add_point(DVec2::new(3.0, 4.0));
        let e = s.add_entity(EntityKind::Circle { center: c, radius: 2.0 }, false);
        s.add_constraint(Constraint::Diameter { e, value: 10.0 }, DVec2::ZERO);
        s.add_constraint(Constraint::Coincident(c, ORIGIN), DVec2::ZERO);
        assert!(s.solve());
        assert_eq!(s.state(), DefinitionState::FullyDefined);
        assert!((s.radius(e).unwrap() - 5.0).abs() < 1e-9);
    }
}

#[cfg(test)]
mod pieces_tests {
    use super::*;
    use crate::sketch::*;

    /// Lines that share nothing are solved one by one: many of them stay
    /// quick to drag, and dragging one leaves the others where they are.
    #[test]
    fn unconnected_lines_are_solved_apart() {
        let n = 500;
        let mut s = Sketch::new();
        for i in 0..n {
            let a = s.add_point(DVec2::new(0.0, i as f64 * 3.0));
            let b = s.add_point(DVec2::new(10.0, i as f64 * 3.0 + 0.5));
            let l = s.add_line(a, b, false);
            s.add_constraint(Constraint::Horizontal(l), DVec2::ZERO);
        }
        assert!(s.solve());
        let before = s.clone();
        let at = std::time::Instant::now();
        assert!(s.solve_with_drag(&[(2, DVec2::new(1.0, 1.0))]));
        // About 5 ms here; it took nearly 2 s when the sketch was one system.
        assert!(at.elapsed().as_secs_f64() < 0.5, "{:?}", at.elapsed());
        for i in 3..s.points.len() {
            assert_eq!(s.p(i), before.p(i), "point {i} moved");
        }
        assert!((s.p(1).y - s.p(2).y).abs() < 1e-9 && s.p(1) != before.p(1));
        assert_eq!(s.report.dof, 3 * n);
        assert_eq!(s.state(), DefinitionState::UnderDefined);
    }

    /// The row reduction as it was, over every entry.
    fn rref_dense(mut j: Vec<Vec<f64>>, n: usize) -> (Vec<Vec<f64>>, Vec<usize>) {
        let m = j.len();
        let mut pivots = vec![];
        let mut row = 0;
        for col in 0..n {
            if row >= m {
                break;
            }
            let piv = (row..m).max_by(|&a, &b| j[a][col].abs().total_cmp(&j[b][col].abs())).unwrap();
            if j[piv][col].abs() < 1e-7 {
                continue;
            }
            j.swap(row, piv);
            let d = j[row][col];
            for k in 0..n {
                j[row][k] /= d;
            }
            for r in 0..m {
                if r != row {
                    let f = j[r][col];
                    if f != 0.0 {
                        for k in 0..n {
                            j[r][k] -= f * j[row][k];
                        }
                    }
                }
            }
            pivots.push(col);
            row += 1;
        }
        (j, pivots)
    }

    /// A chain of `n` lines end to end, each with a length.
    fn chain(n: usize) -> (Sketch, Vec<PointId>) {
        let mut s = Sketch::new();
        let mut ids = vec![s.add_point(DVec2::new(0.0, 5.0))];
        for i in 0..n {
            let a = ids[i];
            let b = s.add_point(DVec2::new((i + 1) as f64 * 10.0, if i % 2 == 0 { 8.0 } else { 5.0 }));
            s.add_line(a, b, false);
            s.add_constraint(Constraint::Distance { a, b, value: 10.5, orient: DistOrient::Aligned }, DVec2::ZERO);
            ids.push(b);
        }
        (s, ids)
    }

    /// Skipping the zeros gives the same numbers as going over every entry.
    #[test]
    fn sparse_row_reduction_matches_the_dense_one() {
        let mut seed = 11u64;
        let mut rnd = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for t in 0..200 {
            let (m, n) = (1 + t % 13, 1 + (t * 7) % 17);
            let j: Vec<Vec<f64>> = (0..m).map(|_| (0..n).map(|_| if rnd() < 0.6 { 0.0 } else { rnd() * 4.0 - 2.0 }).collect()).collect();
            // Some rows repeated, so that the rank falls short.
            let mut j = j;
            if m > 2 {
                j[m - 1] = j[0].iter().map(|v| v * 2.0).collect();
            }
            let (red, pivots, _) = rref(j.clone(), n);
            assert_eq!((red, pivots), rref_dense(j.clone(), n), "case {t}");
            if m == n {
                let b: Vec<f64> = (0..m).map(|_| rnd()).collect();
                let dense = {
                    // The elimination as it was, over every entry.
                    let (mut a, mut b) = (j.clone(), b.clone());
                    let mut ok = true;
                    for col in 0..m {
                        let piv = (col..m).max_by(|&i, &k| a[i][col].abs().total_cmp(&a[k][col].abs())).unwrap();
                        if a[piv][col].abs() < 1e-300 {
                            ok = false;
                            break;
                        }
                        a.swap(col, piv);
                        b.swap(col, piv);
                        for row in col + 1..m {
                            let f = a[row][col] / a[col][col];
                            if f != 0.0 {
                                for k in col..m {
                                    a[row][k] -= f * a[col][k];
                                }
                                b[row] -= f * b[col];
                            }
                        }
                    }
                    ok.then(|| {
                        let mut y = vec![0.0; m];
                        for i in (0..m).rev() {
                            let mut s = b[i];
                            for k in i + 1..m {
                                s -= a[i][k] * y[k];
                            }
                            y[i] = s / a[i][i];
                        }
                        y
                    })
                };
                assert_eq!(lin_solve(j.clone(), b), dense, "case {t}");
            }
        }
        // And on a sketch's own equations.
        let (s, _) = chain(40);
        let sys = System::build(&s);
        let x = sys.read(&s);
        let plan = Plan::new(&s, &sys, &x, &[], sources(&s, 0));
        let m = eval(&s, &sys, &x, &[], &plan.srcs, None).len();
        let j = jacobian(&s, &sys, &x, &[], &plan, m);
        let (red, pivots, _) = rref(j.clone(), x.len());
        assert_eq!((red, pivots), rref_dense(j, x.len()));
    }

    /// A long chain of lengths solves and drags as before, and the time
    /// each size takes is printed (`--nocapture`); the release build is
    /// some ten times quicker than these.
    #[test]
    fn long_chain_drags() {
        for n in [25, 50, 100, 200, 400] {
            let (mut s, ids) = chain(n);
            assert!(s.solve());
            assert_eq!(s.state(), DefinitionState::UnderDefined);
            let mut times = vec![];
            for k in 0..5 {
                let p = s.p(ids[n / 2]) + DVec2::new(0.5 + k as f64 * 0.1, 0.7);
                let at = std::time::Instant::now();
                assert!(s.solve_with_drag(&[(ids[n / 2], p)]), "chain of {n}, drag {k}");
                times.push(at.elapsed());
            }
            times.sort();
            for i in 0..n {
                assert!((s.p(ids[i]).distance(s.p(ids[i + 1])) - 10.5).abs() < 1e-6, "chain of {n}: length {i}");
            }
            println!("chain of {n} lengths: a drag takes {:?} (median of 5)", times[2]);
        }
    }

    /// One relation between fixed points only: it is redundant, as it was
    /// in one system.
    #[test]
    fn a_value_of_fixed_points_is_over_defined() {
        let mut s = Sketch::new();
        let a = s.add_point(DVec2::new(5.0, 0.0));
        let b = s.add_point(DVec2::new(9.0, 3.0));
        s.add_line(a, b, false);
        s.add_constraint(Constraint::FixPoint(a, DVec2::new(5.0, 0.0)), DVec2::ZERO);
        s.add_constraint(Constraint::HorizontalPoints(ORIGIN, ORIGIN), DVec2::ZERO);
        assert!(s.solve());
        assert_eq!(s.state(), DefinitionState::UnderDefined);
        s.add_constraint(Constraint::Distance { a: ORIGIN, b: ORIGIN, value: 0.0, orient: DistOrient::Horizontal }, DVec2::ZERO);
        s.solve();
        assert_eq!(s.state(), DefinitionState::OverDefined);
        assert_eq!(s.report.bad_constraints, vec![2]);
    }
}
