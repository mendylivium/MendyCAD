//! 2D sketch model: points, entities (lines, circles, arcs), relations and
//! driving dimensions. Geometry lives in sketch-plane coordinates (mm).

use glam::DVec2;
use serde::{Deserialize, Serialize};

use crate::solver::{self, SolveReport};

pub type PointId = usize;
pub type EntityId = usize;
pub type ConstraintId = usize;

/// Index of the sketch origin point. It is always present and fixed.
pub const ORIGIN: PointId = 0;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SketchPoint {
    pub pos: DVec2,
    pub fixed: bool,
    pub deleted: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum EntityKind {
    Point { p: PointId },
    Line { a: PointId, b: PointId },
    Circle { center: PointId, radius: f64 },
    /// Counter-clockwise from `start` to `end` around `center`.
    Arc { center: PointId, start: PointId, end: PointId },
    /// Curve through the points of [`Sketch::splines`]`[id]`.
    Spline { id: usize },
    /// Through `a` and `b`, the ends of its two half axes.
    Ellipse { center: PointId, a: PointId, b: PointId },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SplineData {
    pub points: Vec<PointId>,
    pub closed: bool,
    /// Tangents set by hand at the points (spline handles), one place per
    /// point; empty when none is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handles: Vec<Option<DVec2>>,
    /// How strongly the curve is pulled before each point, against after it
    /// (Tangent Weighting 1 over 2): 1, or empty, is as strongly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<f64>,
}

impl SplineData {
    pub fn new(points: Vec<PointId>, closed: bool) -> SplineData {
        SplineData { points, closed, handles: vec![], before: vec![] }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entity {
    pub kind: EntityKind,
    /// Converted from this model edge ("On Edge"): the geometry is fixed and
    /// follows the edge on rebuild.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub converted: Option<crate::document::EdgeRef>,
    /// Set on helper geometry created by snapping or dimensioning to the
    /// model; says which part of the edge it stands for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<EdgeSpot>,
    /// Reference line where this plane crosses the sketch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane: Option<crate::document::PlaneRef>,
    /// Construction geometry (centerlines) does not form profiles.
    pub construction: bool,
    pub deleted: bool,
    /// `converted` is an entity of another sketch, not a model edge: it
    /// follows that sketch.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_sketch: bool,
    /// Its edge went away (a feature was deleted): it stays where it was,
    /// with an error, until the edge is back or the sketch is fixed, instead
    /// of jumping to some other edge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dangling: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum DistOrient {
    Aligned,
    Horizontal,
    Vertical,
}

/// Part of a model edge.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum EdgeSpot {
    Start,
    End,
    Mid,
    Center,
    Edge,
    /// Of a round edge, as the sketch sees it: 0 on its +X side, then +Y,
    /// -X and -Y.
    Quadrant(u8),
    /// Where it goes through the sketch plane: the first time, the second...
    Pierce(u8),
}

/// One equation (group) of an Offset Entities relation.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum OffsetItem {
    /// `p` lies at signed distance `sign * value` from line `src`.
    Line { src: EntityId, p: PointId, sign: f64 },
    /// Same center, radius differs by `sign * value`.
    Round { src: EntityId, dst: EntityId, sign: f64 },
    /// Radius differs by `sign * value`, the centers left to other
    /// relations: the gap between two circles about the same center.
    Gap { src: EntityId, dst: EntityId, sign: f64 },
    /// `p` stays square to the end `src_p` of line `src`.
    Foot { src: EntityId, src_p: PointId, p: PointId },
    /// `p` stays on the ray from the center of arc `src` through `src_p`.
    Radial { src: EntityId, src_p: PointId, p: PointId },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Constraint {
    // ---- geometric relations ----
    Coincident(PointId, PointId),
    Horizontal(EntityId),
    Vertical(EntityId),
    HorizontalPoints(PointId, PointId),
    VerticalPoints(PointId, PointId),
    Parallel(EntityId, EntityId),
    Perpendicular(EntityId, EntityId),
    Collinear(EntityId, EntityId),
    Equal(EntityId, EntityId),
    Tangent(EntityId, EntityId),
    Concentric(EntityId, EntityId),
    Midpoint(PointId, EntityId),
    PointOnLine(PointId, EntityId),
    PointOnCircle(PointId, EntityId),
    /// Fix a point at a location.
    FixPoint(PointId, DVec2),
    /// Two points mirrored about a line.
    Symmetric(PointId, PointId, EntityId),
    // ---- driving dimensions ----
    /// One distance driving a whole offset chain.
    Offset { items: Vec<OffsetItem>, value: f64 },
    Distance { a: PointId, b: PointId, value: f64, orient: DistOrient },
    PointLineDistance { p: PointId, line: EntityId, value: f64 },
    Diameter { e: EntityId, value: f64 },
    Radius { e: EntityId, value: f64 },
    /// Signed angle from line `l1` direction to `l2` direction (radians).
    /// `flip`: from the other way of `l1`, for the angle beside that one.
    Angle {
        l1: EntityId,
        l2: EntityId,
        value: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flip: bool,
    },
}

impl Constraint {
    pub fn is_dimension(&self) -> bool {
        matches!(
            self,
            Constraint::Distance { .. }
                | Constraint::PointLineDistance { .. }
                | Constraint::Diameter { .. }
                | Constraint::Radius { .. }
                | Constraint::Angle { .. }
                | Constraint::Offset { .. }
        )
    }

    /// Value shown to the user (mm or degrees).
    pub fn display_value(&self) -> Option<f64> {
        Some(match self {
            Constraint::Distance { value, .. }
            | Constraint::Offset { value, .. }
            | Constraint::PointLineDistance { value, .. }
            | Constraint::Diameter { value, .. }
            | Constraint::Radius { value, .. } => *value,
            Constraint::Angle { value, .. } => value.abs().to_degrees(),
            _ => return None,
        })
    }

    pub fn set_display_value(&mut self, v: f64) {
        match self {
            Constraint::Distance { value, .. }
            | Constraint::Offset { value, .. }
            | Constraint::PointLineDistance { value, .. }
            | Constraint::Diameter { value, .. }
            | Constraint::Radius { value, .. } => *value = v.abs(),
            Constraint::Angle { value, .. } => *value = value.signum() * v.to_radians(),
            _ => {}
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Constraint::Coincident(..) => "Coincident",
            Constraint::Horizontal(..) | Constraint::HorizontalPoints(..) => "Horizontal",
            Constraint::Vertical(..) | Constraint::VerticalPoints(..) => "Vertical",
            Constraint::Parallel(..) => "Parallel",
            Constraint::Perpendicular(..) => "Perpendicular",
            Constraint::Collinear(..) => "Collinear",
            Constraint::Equal(..) => "Equal",
            Constraint::Tangent(..) => "Tangent",
            Constraint::Concentric(..) => "Concentric",
            Constraint::Midpoint(..) => "Midpoint",
            Constraint::PointOnLine(..) | Constraint::PointOnCircle(..) => "Coincident",
            Constraint::FixPoint(..) => "Fix",
            Constraint::Distance { .. } | Constraint::PointLineDistance { .. } => "Distance",
            Constraint::Diameter { .. } => "Diameter",
            Constraint::Radius { .. } => "Radius",
            Constraint::Angle { .. } => "Angle",
            Constraint::Symmetric(..) => "Symmetric",
            Constraint::Offset { .. } => "Offset",
        }
    }

    pub fn points(&self) -> Vec<PointId> {
        match self {
            Constraint::Coincident(a, b)
            | Constraint::HorizontalPoints(a, b)
            | Constraint::VerticalPoints(a, b)
            | Constraint::Distance { a, b, .. } => vec![*a, *b],
            Constraint::Midpoint(p, _)
            | Constraint::PointOnLine(p, _)
            | Constraint::PointOnCircle(p, _)
            | Constraint::FixPoint(p, _)
            | Constraint::PointLineDistance { p, .. } => vec![*p],
            Constraint::Symmetric(a, b, _) => vec![*a, *b],
            Constraint::Offset { items, .. } => items
                .iter()
                .flat_map(|i| match *i {
                    OffsetItem::Line { p, .. } => vec![p],
                    OffsetItem::Round { .. } | OffsetItem::Gap { .. } => vec![],
                    OffsetItem::Foot { src_p, p, .. } | OffsetItem::Radial { src_p, p, .. } => vec![src_p, p],
                })
                .collect(),
            _ => vec![],
        }
    }

    pub fn entities(&self) -> Vec<EntityId> {
        match self {
            Constraint::Horizontal(e) | Constraint::Vertical(e) => vec![*e],
            Constraint::Parallel(a, b)
            | Constraint::Perpendicular(a, b)
            | Constraint::Collinear(a, b)
            | Constraint::Equal(a, b)
            | Constraint::Tangent(a, b)
            | Constraint::Concentric(a, b)
            | Constraint::Angle { l1: a, l2: b, .. } => vec![*a, *b],
            Constraint::Offset { items, .. } => items
                .iter()
                .flat_map(|i| match *i {
                    OffsetItem::Round { src, dst, .. } | OffsetItem::Gap { src, dst, .. } => vec![src, dst],
                    OffsetItem::Line { src, .. } | OffsetItem::Foot { src, .. } | OffsetItem::Radial { src, .. } => vec![src],
                })
                .collect(),
            Constraint::Symmetric(_, _, e)
            | Constraint::Midpoint(_, e)
            | Constraint::PointOnLine(_, e)
            | Constraint::PointOnCircle(_, e)
            | Constraint::Diameter { e, .. }
            | Constraint::Radius { e, .. }
            | Constraint::PointLineDistance { line: e, .. } => vec![*e],
            _ => vec![],
        }
    }
}

/// One copy of a sketch pattern: where it is put (turned about the point
/// `center` when there is one), the seed's points and the copy's, and the
/// entities it is made of.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LinkedCopy {
    pub place: crate::sketch_ops::Placement,
    #[serde(default)]
    pub center: Option<PointId>,
    pub points: Vec<(PointId, PointId)>,
    pub entities: Vec<EntityId>,
}

/// A picture on the sketch plane (Tools > Sketch Tools > Sketch Picture): a
/// PNG, its lower left corner, size and turn in the sketch, and how much
/// can be seen through it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SketchPicture {
    pub name: String,
    pub image: crate::import::Blob,
    pub origin: DVec2,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub angle_deg: f64,
    /// 0 opaque, 1 not seen.
    #[serde(default)]
    pub transparency: f32,
    #[serde(default)]
    pub flip: bool,
}

impl SketchPicture {
    /// Its four corners in the sketch: lower left, lower right, upper right, upper left.
    pub fn corners(&self) -> [DVec2; 4] {
        let r = DVec2::from_angle(self.angle_deg.to_radians());
        [DVec2::ZERO, DVec2::new(self.width, 0.0), DVec2::new(self.width, self.height), DVec2::new(0.0, self.height)].map(|p| self.origin + r.rotate(p))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SketchConstraint {
    pub kind: Constraint,
    /// Where the dimension text sits (sketch coords). Unused for relations.
    pub label: DVec2,
    pub deleted: bool,
    /// Reference dimension: measures, does not drive.
    #[serde(default)]
    pub driven: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DefinitionState {
    #[default]
    UnderDefined,
    FullyDefined,
    OverDefined,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sketch {
    pub points: Vec<SketchPoint>,
    pub entities: Vec<Entity>,
    pub constraints: Vec<SketchConstraint>,
    #[serde(default)]
    pub texts: Vec<crate::text::SketchText>,
    #[serde(default)]
    pub splines: Vec<SplineData>,
    /// The face it was sketched on was deleted: it has an error until Edit
    /// Sketch Plane gives it another, instead of jumping to some other face.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plane_lost: bool,
    /// Where it lay then: it stays there meanwhile, and what is made of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_plane: Option<crate::Frame>,
    /// Copies made by sketch patterns, that follow their seeds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked: Vec<LinkedCopy>,
    /// Sketch Picture: pictures on the sketch plane, to trace over.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<SketchPicture>,
    /// Solver output, refreshed by [`Sketch::solve`]. Not persisted.
    #[serde(skip)]
    pub report: SolveReport,
}

impl Default for Sketch {
    fn default() -> Self {
        Self::new()
    }
}

impl Sketch {
    pub fn new() -> Self {
        let mut s = Sketch { points: vec![], entities: vec![], constraints: vec![], texts: vec![], splines: vec![], plane_lost: false, last_plane: None, linked: vec![], pictures: vec![], report: SolveReport::default() };
        s.points.push(SketchPoint { pos: DVec2::ZERO, fixed: true, deleted: false });
        s
    }

    pub fn add_point(&mut self, pos: DVec2) -> PointId {
        self.points.push(SketchPoint { pos, fixed: false, deleted: false });
        self.points.len() - 1
    }

    pub fn add_entity(&mut self, kind: EntityKind, construction: bool) -> EntityId {
        self.entities.push(Entity { kind, converted: None, reference: None, plane: None, construction, deleted: false, from_sketch: false, dangling: false });
        self.entities.len() - 1
    }

    pub fn add_line(&mut self, a: PointId, b: PointId, construction: bool) -> EntityId {
        self.add_entity(EntityKind::Line { a, b }, construction)
    }

    pub fn add_constraint(&mut self, kind: Constraint, label: DVec2) -> ConstraintId {
        self.constraints.push(SketchConstraint { kind, label, deleted: false, driven: false });
        self.constraints.len() - 1
    }

    pub fn p(&self, id: PointId) -> DVec2 {
        self.points[id].pos
    }

    pub fn live_entities(&self) -> impl Iterator<Item = (EntityId, &Entity)> {
        self.entities.iter().enumerate().filter(|(_, e)| !e.deleted)
    }

    pub fn live_constraints(&self) -> impl Iterator<Item = (ConstraintId, &SketchConstraint)> {
        self.constraints.iter().enumerate().filter(|(_, c)| !c.deleted)
    }

    /// Points referenced by an entity.
    pub fn entity_points(&self, e: EntityId) -> Vec<PointId> {
        match self.entities[e].kind {
            EntityKind::Point { p } => vec![p],
            EntityKind::Line { a, b } => vec![a, b],
            EntityKind::Circle { center, .. } => vec![center],
            EntityKind::Arc { center, start, end } => vec![center, start, end],
            EntityKind::Ellipse { center, a, b } => vec![center, a, b],
            EntityKind::Spline { id } => self.splines.get(id).map(|s| s.points.clone()).unwrap_or_default(),
        }
    }

    pub fn radius(&self, e: EntityId) -> Option<f64> {
        match self.entities[e].kind {
            EntityKind::Circle { radius, .. } => Some(radius),
            EntityKind::Arc { center, start, .. } => Some(self.p(start).distance(self.p(center))),
            _ => None,
        }
    }

    pub fn center(&self, e: EntityId) -> Option<PointId> {
        match self.entities[e].kind {
            EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } => Some(center),
            _ => None,
        }
    }

    /// Delete an entity together with the constraints that reference it and
    /// any points no longer used by another entity.
    pub fn delete_entity(&mut self, e: EntityId) {
        if self.entities[e].deleted {
            return;
        }
        self.entities[e].deleted = true;
        let pts = self.entity_points(e);
        for c in self.constraints.iter_mut() {
            if !c.deleted && c.kind.entities().contains(&e) {
                c.deleted = true;
            }
        }
        for p in pts {
            if p == ORIGIN {
                continue;
            }
            let used = self.live_entities().any(|(i, _)| self.entity_points(i).contains(&p));
            if !used {
                self.points[p].deleted = true;
                for c in self.constraints.iter_mut() {
                    if !c.deleted && c.kind.points().contains(&p) {
                        c.deleted = true;
                    }
                }
            }
        }
    }

    pub fn live_orphans(&self) -> bool {
        self.points.iter().enumerate().any(|(i, p)| i != ORIGIN && !p.deleted && !self.live_entities().any(|(e, _)| self.entity_points(e).contains(&i)))
    }

    /// Drop points no entity uses (e.g. the start of a cancelled line).
    /// Returns true when something was removed.
    pub fn prune_orphans(&mut self) -> bool {
        let mut used = vec![false; self.points.len()];
        used[ORIGIN] = true;
        for (e, _) in self.live_entities() {
            for p in self.entity_points(e) {
                used[p] = true;
            }
        }
        let mut changed = false;
        for (i, u) in used.iter().enumerate() {
            if !u && !self.points[i].deleted {
                self.points[i].deleted = true;
                changed = true;
                for c in self.constraints.iter_mut().filter(|c| c.kind.points().contains(&i)) {
                    c.deleted = true;
                }
            }
        }
        changed
    }

    pub fn delete_constraint(&mut self, c: ConstraintId) {
        self.constraints[c].deleted = true;
    }

    /// Solve all constraints, updating point positions in place and the
    /// definition report. Returns `true` when every constraint is satisfied.
    pub fn solve(&mut self) -> bool {
        self.solve_with_drag(&[])
    }

    /// Solve while softly pulling points towards targets (mouse drag).
    pub fn solve_with_drag(&mut self, drag: &[(PointId, DVec2)]) -> bool {
        self.sync_linked();
        let report = solver::solve(self, drag);
        let ok = report.converged;
        self.report = report;
        self.sync_linked();
        for i in 0..self.constraints.len() {
            if self.constraints[i].driven && !self.constraints[i].deleted {
                if let Some(v) = self.measure(&self.constraints[i].kind) {
                    let shown = if matches!(self.constraints[i].kind, Constraint::Angle { .. }) { v.abs().to_degrees() } else { v };
                    self.constraints[i].kind.set_display_value(shown);
                }
            }
        }
        ok
    }

    /// Pattern copies go where their seeds are now. A copy whose seed is
    /// gone is let free; one that is deleted is forgotten.
    pub fn sync_linked(&mut self) {
        let mut links = std::mem::take(&mut self.linked);
        links.retain(|l| l.entities.iter().any(|e| self.entities.get(*e).is_some_and(|x| !x.deleted)));
        for l in &mut links {
            let alive = |s: &Sketch, p: PointId| s.points.get(p).is_some_and(|x| !x.deleted);
            let center = l.center.filter(|c| alive(self, *c)).map_or(l.place.center, |c| self.points[c].pos);
            let place = crate::sketch_ops::Placement { center, ..l.place };
            l.points.retain(|&(s, c)| {
                if !alive(self, c) {
                    return false;
                }
                if !alive(self, s) {
                    self.points[c].fixed = false;
                    return false;
                }
                self.points[c].pos = place.apply(self.points[s].pos);
                true
            });
        }
        links.retain(|l| !l.points.is_empty());
        self.linked = links;
    }

    pub fn state(&self) -> DefinitionState {
        self.report.state
    }

    pub fn add_spline(&mut self, points: Vec<PointId>, closed: bool, construction: bool) -> EntityId {
        self.splines.push(SplineData::new(points, closed));
        self.add_entity(EntityKind::Spline { id: self.splines.len() - 1 }, construction)
    }

    pub fn spline(&self, e: EntityId) -> Option<&SplineData> {
        match self.entities.get(e)?.kind {
            EntityKind::Spline { id } => self.splines.get(id),
            _ => None,
        }
    }

    /// Points along a spline, for drawing (a closed one ends where it began).
    pub fn spline_samples(&self, e: EntityId) -> Vec<DVec2> {
        if let EntityKind::Ellipse { center, a, b } = self.entities[e].kind {
            let (c, u, v) = (self.p(center), self.p(a) - self.p(center), self.p(b) - self.p(center));
            return (0..=72).map(|i| std::f64::consts::TAU * (i % 72) as f64 / 72.0).map(|t| c + u * t.cos() + v * t.sin()).collect();
        }
        let Some(s) = self.spline(e) else { return vec![] };
        let p: Vec<DVec2> = s.points.iter().map(|p| self.p(*p)).collect();
        let mut out = crate::spline::sample_with(&p, s.closed, &s.handles, &s.before);
        if s.closed && !out.is_empty() {
            out.push(out[0]);
        }
        out
    }

    /// Straight slot between two center points.
    pub fn add_slot(&mut self, c1: PointId, c2: PointId, radius: f64) -> EntityId {
        let (a, b) = (self.p(c1), self.p(c2));
        let n = (b - a).normalize_or(DVec2::X).perp() * radius;
        let p = [a + n, b + n, b - n, a - n].map(|q| self.add_point(q));
        let top = self.add_line(p[0], p[1], false);
        let end2 = self.add_entity(EntityKind::Arc { center: c2, start: p[2], end: p[1] }, false);
        let bottom = self.add_line(p[2], p[3], false);
        let end1 = self.add_entity(EntityKind::Arc { center: c1, start: p[0], end: p[3] }, false);
        self.add_line(c1, c2, true);
        for (l, arc) in [(top, end2), (bottom, end2), (bottom, end1), (top, end1)] {
            self.add_constraint(Constraint::Tangent(l, arc), DVec2::ZERO);
        }
        self.add_constraint(Constraint::Equal(end1, end2), DVec2::ZERO);
        top
    }

    /// Whether all of an entity's degrees of freedom are fixed (draw black).
    pub fn entity_defined(&self, e: EntityId) -> bool {
        let r = &self.report;
        let pts_ok = self.entity_points(e).iter().all(|p| r.point_defined.get(*p).copied().unwrap_or(false));
        let rad_ok = match self.entities[e].kind {
            EntityKind::Circle { .. } => r.radius_defined.get(e).copied().unwrap_or(false),
            _ => true,
        };
        pts_ok && rad_ok
    }

    /// Current measured value for a dimension constraint (for "driven" display
    /// and for creating a dimension at the current geometry).
    pub fn measure(&self, c: &Constraint) -> Option<f64> {
        Some(match c {
            Constraint::Distance { a, b, orient, .. } => {
                let d = self.p(*b) - self.p(*a);
                match orient {
                    DistOrient::Aligned => d.length(),
                    DistOrient::Horizontal => d.x.abs(),
                    DistOrient::Vertical => d.y.abs(),
                }
            }
            Constraint::PointLineDistance { p, line, .. } => {
                let (a, b) = self.line_points(*line)?;
                point_line_distance(self.p(*p), self.p(a), self.p(b)).abs()
            }
            Constraint::Diameter { e, .. } => self.radius(*e)? * 2.0,
            Constraint::Radius { e, .. } => self.radius(*e)?,
            Constraint::Offset { items, .. } => match items[..] {
                [OffsetItem::Gap { src, dst, sign }] => (self.radius(dst)? - self.radius(src)?) * sign,
                _ => return None,
            },
            Constraint::Angle { l1, l2, flip, .. } => {
                let u = self.line_dir(*l1)? * if *flip { -1.0 } else { 1.0 };
                let v = self.line_dir(*l2)?;
                u.perp_dot(v).atan2(u.dot(v))
            }
            _ => return None,
        })
    }

    pub fn line_points(&self, e: EntityId) -> Option<(PointId, PointId)> {
        match self.entities.get(e)?.kind {
            EntityKind::Line { a, b } => Some((a, b)),
            _ => None,
        }
    }

    pub fn line_dir(&self, e: EntityId) -> Option<DVec2> {
        let (a, b) = self.line_points(e)?;
        Some(self.p(b) - self.p(a))
    }

    /// Distance from `q` to an entity (for picking).
    pub fn distance_to_entity(&self, e: EntityId, q: DVec2) -> f64 {
        match self.entities[e].kind {
            EntityKind::Point { p } => self.p(p).distance(q),
            EntityKind::Line { a, b } => segment_distance(q, self.p(a), self.p(b)),
            EntityKind::Spline { .. } | EntityKind::Ellipse { .. } => self.spline_samples(e).windows(2).map(|w| segment_distance(q, w[0], w[1])).fold(f64::INFINITY, f64::min),
            EntityKind::Circle { center, radius } => (self.p(center).distance(q) - radius).abs(),
            EntityKind::Arc { center, start, end } => {
                let c = self.p(center);
                let r = self.p(start).distance(c);
                let a0 = angle_of(self.p(start) - c);
                let a1 = angle_of(self.p(end) - c);
                let aq = angle_of(q - c);
                if angle_in_ccw_range(aq, a0, a1) {
                    (q.distance(c) - r).abs()
                } else {
                    q.distance(self.p(start)).min(q.distance(self.p(end)))
                }
            }
        }
    }

    /// Bounding box of live geometry.
    pub fn bounds(&self) -> Option<(DVec2, DVec2)> {
        let mut lo = DVec2::splat(f64::INFINITY);
        let mut hi = DVec2::splat(f64::NEG_INFINITY);
        let mut any = false;
        for (id, e) in self.live_entities() {
            for p in self.entity_points(id) {
                lo = lo.min(self.p(p));
                hi = hi.max(self.p(p));
                any = true;
            }
            if let EntityKind::Ellipse { center, a, b } = e.kind {
                for p in [a, b] {
                    let q = self.p(center) * 2.0 - self.p(p);
                    lo = lo.min(q);
                    hi = hi.max(q);
                }
            }
            if let EntityKind::Circle { center, radius } = e.kind {
                lo = lo.min(self.p(center) - DVec2::splat(radius));
                hi = hi.max(self.p(center) + DVec2::splat(radius));
            }
        }
        any.then_some((lo, hi))
    }

    /// First construction line, used as the default revolve axis.
    pub fn first_centerline(&self) -> Option<EntityId> {
        self.live_entities().find(|(_, e)| e.construction && e.reference.is_none() && matches!(e.kind, EntityKind::Line { .. })).map(|(i, _)| i)
    }
}

pub fn angle_of(v: DVec2) -> f64 {
    v.y.atan2(v.x)
}

/// Is angle `a` inside the CCW sweep from `a0` to `a1`?
pub fn angle_in_ccw_range(a: f64, a0: f64, a1: f64) -> bool {
    let tau = std::f64::consts::TAU;
    let sweep = (a1 - a0).rem_euclid(tau);
    let rel = (a - a0).rem_euclid(tau);
    rel <= sweep
}

pub fn segment_distance(q: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-18 {
        return q.distance(a);
    }
    let t = ((q - a).dot(ab) / len2).clamp(0.0, 1.0);
    q.distance(a + ab * t)
}

/// Signed perpendicular distance from `p` to the infinite line `a`-`b`.
pub fn point_line_distance(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len = ab.length();
    if len < 1e-12 {
        return p.distance(a);
    }
    ab.perp_dot(p - a) / len
}
