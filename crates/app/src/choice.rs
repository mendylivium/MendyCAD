//! Options of a PropertyManager chosen by picture: a row of small buttons,
//! each a drawing of what the option does, the chosen one lit and named.
//! And the bold Reverse Direction button, with its row for the panels.

use bevy_egui::egui::{self, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

/// What a tile shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pic {
    Emboss, Deboss, Scribe,
    ChamferAngle, ChamferTwo, ChamferEqual, ChamferVertex,
    FilletConstant, FilletVariable, FilletFace, FilletRound,
    HemClosed, HemOpen, HemTear, HemRolled,
    /// Where a flange stands from the edge.
    FlangeInside, FlangeOutside, FlangeBend,
    /// From where its length is measured.
    SharpOuter, SharpInner, SharpTangent,
    ReliefRect, ReliefObround, ReliefTear,
    /// Material on the one side of a line, on both, on the other.
    SideFirst, SideBoth, SideSecond,
    RibParallel, RibNormal,
    GussetTriangle, GussetPolygon, AtStart, AtMiddle, AtEnd,
    CapOut, CapIn, CornerSharp, CornerCut, CornerRound,
    Miter, Butt1, Butt2, NoCorner,
    ThreadCut, ThreadExtrude, HandRight, HandLeft, EndLength, EndTurns,
    HelixTaper, HelixFlat, Clockwise, Counter,
    Add, Subtract, Common, DeleteBodies, KeepBodies, Centroid, Origin,
    FaceDelete, FacePatch, FaceOffset, FaceMove, FaceTurn, ToolKeep, ToolRemove,
    RuledTangent, RuledNormal, RuledPlane, ExtendSame, ExtendLinear, FillHoles, FillEdges,
    DeformPoint, DeformCurve, StiffLow, StiffMid, StiffHigh,
    Bend, Twist, Taper, Stretch, HoldMiddle, HoldFirst, HoldSecond,
    Louver, Bead, Dimple, OwnForm,
    FillPerforation, FillCircles, FillSquares, FillPolygons, SeedCircle, SeedSquare, SeedDiamond, SeedPolygon, SeedFeature, SeedCut,
    ProfileSketch, ProfileCircle, PathFollow, PathConstant, OnFaces, OnSketch,
    Bore, Sink, Plain,
    CapArcs, CapLines, Inscribed, Circumscribed, BySpacing, ByReference, CurveStart, CurveEnd,
    Lip, Groove, Explicit, Parametric,
    ReachLength, ReachPoint, ReachSurface, TrimOne, TrimMutual, KeepOne, KeepOther, KeepAll,
    FlangeSharp, FlangeTangent, SegmentPoints, SegmentParts,
}

const INK: Color32 = Color32::from_rgb(48, 56, 70);
const STEEL: Color32 = Color32::from_rgb(196, 204, 216);
const STEEL_TOP: Color32 = Color32::from_rgb(226, 231, 238);
const STEEL_DARK: Color32 = Color32::from_rgb(150, 160, 176);
const GOLD: Color32 = Color32::from_rgb(247, 192, 58);
const GOLD_TOP: Color32 = Color32::from_rgb(255, 222, 122);
const GOLD_DARK: Color32 = Color32::from_rgb(208, 150, 30);
const BLUE: Color32 = Color32::from_rgb(28, 100, 214);
const AZURE: Color32 = Color32::from_rgb(134, 184, 246);
const RED: Color32 = Color32::from_rgb(214, 52, 44);
const ROSE: Color32 = Color32::from_rgb(244, 150, 140);
const GREEN: Color32 = Color32::from_rgb(36, 152, 66);

type P = (f32, f32);

/// Draws in a square of 1 by 1, y down.
struct Pen<'a> {
    p: &'a Painter,
    r: Rect,
    /// Width of a thin line.
    w: f32,
}

impl Pen<'_> {
    fn at(&self, (x, y): P) -> Pos2 {
        pos2(self.r.left() + self.r.width() * x, self.r.top() + self.r.height() * y)
    }

    fn k(&self, v: f32) -> f32 {
        self.r.width() * v
    }

    fn path(&self, pts: &[P], w: f32, c: Color32) {
        self.p.add(Shape::line(pts.iter().map(|q| self.at(*q)).collect(), Stroke::new(self.w * w, c)));
    }

    fn ring(&self, pts: &[P], w: f32, c: Color32) {
        self.p.add(Shape::closed_line(pts.iter().map(|q| self.at(*q)).collect(), Stroke::new(self.w * w, c)));
    }

    fn dash(&self, pts: &[P], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|q| self.at(*q)).collect();
        self.p.extend(Shape::dashed_line(&v, Stroke::new(self.w, c), self.k(0.1), self.k(0.07)));
    }

    /// Fills any outline that does not cross itself.
    fn fill(&self, pts: &[P], c: Color32) {
        let area: f32 = (0..pts.len()).map(|i| cross((0., 0.), pts[i], pts[(i + 1) % pts.len()])).sum();
        let mut left: Vec<usize> = if area > 0.0 { (0..pts.len()).collect() } else { (0..pts.len()).rev().collect() };
        let mut m = egui::Mesh::default();
        for q in pts {
            m.colored_vertex(self.at(*q), c);
        }
        while left.len() > 2 {
            let n = left.len();
            let ear = (0..n).find(|i| {
                let (a, b, d) = (left[(i + n - 1) % n], left[*i], left[(i + 1) % n]);
                cross(pts[a], pts[b], pts[d]) >= 0.0
                    && !left.iter().any(|q| *q != a && *q != b && *q != d && cross(pts[a], pts[b], pts[*q]) > 1e-6 && cross(pts[b], pts[d], pts[*q]) > 1e-6 && cross(pts[d], pts[a], pts[*q]) > 1e-6)
            });
            let i = ear.unwrap_or(0);
            m.add_triangle(left[(i + n - 1) % n] as u32, left[i] as u32, left[(i + 1) % n] as u32);
            left.remove(i);
        }
        self.p.add(Shape::mesh(m));
    }

    /// Filled, with a thin edge.
    fn area(&self, pts: &[P], c: Color32) {
        self.fill(pts, c);
        self.ring(pts, 1.0, INK);
    }

    fn rect(&self, a: P, b: P, c: Color32) {
        self.area(&[a, (b.0, a.1), b, (a.0, b.1)], c);
    }

    fn dot(&self, c: P, d: f32, col: Color32) {
        self.p.circle_filled(self.at(c), self.k(d), col);
    }

    fn circle(&self, c: P, d: f32, fill: Color32, w: f32, edge: Color32) {
        self.p.circle(self.at(c), self.k(d), fill, Stroke::new(self.w * w, edge));
    }

    fn arrow(&self, a: P, b: P, c: Color32) {
        let (from, to) = (self.at(a), self.at(b));
        let d = (to - from).normalized();
        let n = vec2(-d.y, d.x);
        let s = self.k(0.15);
        self.p.line_segment([from, to - d * s * 0.8], Stroke::new(self.w * 1.7, c));
        self.p.add(Shape::convex_polygon(vec![to, to - d * s + n * s * 0.62, to - d * s - n * s * 0.62], c, Stroke::NONE));
    }

    /// An arrow bent along `pts`.
    fn bent_arrow(&self, pts: &[P], c: Color32) {
        self.path(&pts[..pts.len() - 1], 1.7, c);
        self.arrow(pts[pts.len() - 2], pts[pts.len() - 1], c);
    }

    /// A length between two points, with ticks at its ends.
    fn dim(&self, a: P, b: P, c: Color32) {
        self.path(&[a, b], 1.6, c);
        let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(1e-6);
        let n = (-(b.1 - a.1) / l * 0.07, (b.0 - a.0) / l * 0.07);
        for q in [a, b] {
            self.path(&[(q.0 - n.0, q.1 - n.1), (q.0 + n.0, q.1 + n.1)], 1.6, c);
        }
    }

    /// A strip of sheet seen from its end.
    fn sheet(&self, pts: &[P], c: Color32) {
        self.path(pts, 6.4, INK);
        self.path(pts, 4.2, c);
    }

    /// A box seen from a corner; x to the lower right, y to the lower left,
    /// z up.
    fn cuboid(&self, x: P, y: P, z: P, c: [Color32; 3]) {
        self.area(&[iso(x.0, y.0, z.1), iso(x.1, y.0, z.1), iso(x.1, y.1, z.1), iso(x.0, y.1, z.1)], c[0]);
        self.area(&[iso(x.0, y.1, z.1), iso(x.1, y.1, z.1), iso(x.1, y.1, z.0), iso(x.0, y.1, z.0)], c[1]);
        self.area(&[iso(x.1, y.0, z.1), iso(x.1, y.1, z.1), iso(x.1, y.1, z.0), iso(x.1, y.0, z.0)], c[2]);
    }

    /// A body between a front and a back outline; `side` colors the strip of
    /// each edge, where one is to be seen.
    fn body(&self, front: &[P], back: &[P], c: Color32, side: impl Fn(usize) -> Color32) {
        let n = front.len();
        let area: f32 = (0..n).map(|i| cross((0., 0.), front[i], front[(i + 1) % n])).sum();
        for i in 0..n {
            let j = (i + 1) % n;
            if cross(front[i], front[j], back[j]) * area.signum() < -1e-5 {
                self.fill(&[front[i], front[j], back[j], back[i]], side(i));
            }
        }
        // The edges of what is seen; those between strips of one color not.
        for i in 0..n {
            let (h, j) = ((i + n - 1) % n, (i + 1) % n);
            let seen = |a: usize, b: usize| cross(front[a], front[b], back[b]) * area.signum() < -1e-5;
            if seen(i, j) {
                self.path(&[back[i], back[j]], 1.0, INK);
            }
            if (seen(h, i) || seen(i, j)) && !(seen(h, i) && seen(i, j) && side(h) == side(i)) {
                self.path(&[front[i], back[i]], 1.0, INK);
            }
        }
        self.area(front, c);
    }

    fn text(&self, c: P, t: &str, size: f32, col: Color32) {
        self.p.text(self.at(c), egui::Align2::CENTER_CENTER, t, FontId::proportional(self.k(size)), col);
    }
}

fn cross(a: P, b: P, c: P) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

fn iso(x: f32, y: f32, z: f32) -> P {
    (0.5 + (x - y) * 0.46, 0.3 + (x + y) * 0.23 - z * 0.5)
}

/// Points of an arc, in degrees, y down.
fn arc(c: P, rx: f32, ry: f32, from: f32, to: f32) -> Vec<P> {
    let n = ((to - from).abs() / 9.0).ceil().max(2.0) as usize;
    (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / n as f32).to_radians();
            (c.0 + rx * a.cos(), c.1 + ry * a.sin())
        })
        .collect()
}

fn wave(n: usize, f: impl Fn(f32) -> P) -> Vec<P> {
    (0..=n).map(|i| f(i as f32 / n as f32)).collect()
}

fn moved(p: &[P], d: P) -> Vec<P> {
    p.iter().map(|q| (q.0 + d.0, q.1 + d.1)).collect()
}

const STEELS: [Color32; 3] = [STEEL_TOP, STEEL, STEEL_DARK];
const GOLDS: [Color32; 3] = [GOLD_TOP, GOLD, GOLD_DARK];

/// Draws `pic` in `rect`.
pub fn paint(painter: &Painter, rect: Rect, pic: Pic) {
    let g = Pen { p: painter, r: rect, w: (rect.width() / 34.0).max(0.72) };
    // A hexagon, a corner on top.
    let hexagon = |c: P, d: f32| -> Vec<P> { (0..6).map(|i| { let a = (i as f32 * 60.0 - 90.0).to_radians(); (c.0 + d * a.cos(), c.1 + d * a.sin()) }).collect() };
    match pic {
        Pic::Emboss => {
            g.cuboid((0., 1.), (0., 1.), (-0.3, -0.05), STEELS);
            g.cuboid((0.25, 0.75), (0.25, 0.75), (-0.05, 0.22), GOLDS);
        }
        Pic::Deboss => {
            g.cuboid((0., 1.), (0., 1.), (-0.3, -0.05), STEELS);
            let (a, b, d) = (0.2, 0.8, 0.2);
            let q = |x: f32, y: f32| iso(x, y, -0.05);
            g.fill(&[q(a + d, a + d), q(b, a + d), q(b, b), q(a + d, b)], GOLD);
            g.fill(&[q(a, a), q(b, a), q(b, a + d), q(a + d, a + d)], Color32::from_rgb(120, 130, 148));
            g.fill(&[q(a, a), q(a + d, a + d), q(a + d, b), q(a, b)], STEEL_DARK);
            g.path(&[q(a, a), q(a + d, a + d)], 1.0, INK);
            g.path(&[q(a + d, b), q(a + d, a + d), q(b, a + d)], 1.0, INK);
            g.ring(&[q(a, a), q(b, a), q(b, b), q(a, b)], 1.0, INK);
        }
        Pic::Scribe => {
            g.cuboid((0., 1.), (0., 1.), (-0.3, -0.05), STEELS);
            let q = |x: f32, y: f32| iso(x, y, -0.05);
            g.ring(&[q(0.22, 0.22), q(0.78, 0.22), q(0.78, 0.78), q(0.22, 0.78)], 2.2, BLUE);
        }
        Pic::ChamferAngle | Pic::ChamferTwo | Pic::ChamferEqual => {
            let (a, b) = match pic { Pic::ChamferTwo => ((0.32, 0.26), (0.8, 0.54)), Pic::ChamferAngle => ((0.42, 0.26), (0.8, 0.58)), _ => ((0.42, 0.26), (0.8, 0.64)) };
            g.area(&[(0.06, 0.94), (0.06, 0.26), a, b, (0.8, 0.94)], STEEL);
            g.path(&[a, b], 3.0, GOLD_DARK);
            g.dash(&[a, (0.8, 0.26), b], INK);
            g.dim((a.0, 0.11), (0.8, 0.11), BLUE);
            match pic {
                Pic::ChamferAngle => {
                    g.path(&arc(b, 0.24, 0.24, -90.0, -140.0), 1.8, RED);
                    g.path(&arc(b, 0.17, 0.17, -90.0, -140.0), 1.2, RED);
                }
                Pic::ChamferTwo => g.dim((0.93, 0.26), (0.93, b.1), RED),
                _ => g.dim((0.93, 0.26), (0.93, b.1), BLUE),
            }
        }
        Pic::ChamferVertex => {
            g.cuboid((0.02, 0.98), (0.02, 0.98), (-0.55, 0.25), STEELS);
            let c = iso(0.98, 0.98, 0.25);
            g.area(&[iso(0.98, 0.42, 0.25), iso(0.42, 0.98, 0.25), (c.0, c.1 + 0.26)], GOLD);
        }
        Pic::FilletConstant | Pic::FilletVariable => {
            let shape = |r: f32| {
                let mut v = vec![(0.05, 0.94), (0.05, 0.38)];
                v.extend(arc((0.66 - r, 0.38 + r), r, r, -90.0, 0.0));
                v.push((0.66, 0.94));
                v
            };
            let n = shape(0.3).len();
            let back = moved(&shape(if pic == Pic::FilletVariable { 0.1 } else { 0.3 }), (0.28, -0.28));
            g.body(&shape(0.3), &back, STEEL, |i| if i == 1 { STEEL_TOP } else if i == n - 2 { STEEL_DARK } else { GOLD });
        }
        Pic::FilletFace => {
            let mut v = vec![(0.05, 0.94), (0.05, 0.3), (0.24, 0.3)];
            v.extend(arc((0.52, 0.46), 0.28, 0.28, 180.0, 90.0));
            v.extend([(0.7, 0.74), (0.7, 0.94)]);
            let n = v.len();
            g.body(&v, &moved(&v, (0.25, -0.22)), STEEL, |i| match i { 2 => AZURE, i if i == n - 3 => ROSE, i if i == n - 2 || i == 1 => STEEL_TOP, _ => GOLD });
        }
        Pic::FilletRound => {
            let mut v = vec![(0.14, 0.94)];
            v.extend(arc((0.38, 0.5), 0.24, 0.24, -180.0, 0.0));
            v.push((0.62, 0.94));
            let n = v.len();
            g.body(&v, &moved(&v, (0.26, -0.22)), STEEL, |i| if i == n - 2 { ROSE } else { GOLD });
            g.path(&[(0.14, 0.94), (0.14, 0.5)], 2.6, BLUE);
        }
        Pic::HemClosed => {
            let mut v = vec![(0.02, 0.62), (0.8, 0.62)];
            v.extend(arc((0.8, 0.535), 0.085, 0.085, 90.0, -90.0));
            v.push((0.36, 0.45));
            g.sheet(&v, GOLD);
            g.sheet(&[(0.02, 0.62), (0.7, 0.62)], STEEL);
        }
        Pic::HemOpen => {
            let mut v = vec![(0.02, 0.7), (0.72, 0.7)];
            v.extend(arc((0.72, 0.53), 0.17, 0.17, 90.0, -90.0));
            v.push((0.34, 0.36));
            g.sheet(&v, GOLD);
            g.sheet(&[(0.02, 0.7), (0.7, 0.7)], STEEL);
        }
        Pic::HemTear => {
            let mut v = vec![(0.02, 0.74), (0.7, 0.74)];
            v.extend(arc((0.7, 0.52), 0.22, 0.22, 90.0, -112.0));
            v.push((0.26, 0.58));
            g.sheet(&v, GOLD);
            g.sheet(&[(0.02, 0.74), (0.7, 0.74)], STEEL);
        }
        Pic::HemRolled => {
            let mut v = vec![(0.02, 0.78), (0.6, 0.78)];
            v.extend(arc((0.6, 0.49), 0.29, 0.29, 90.0, -180.0));
            g.sheet(&v, GOLD);
            g.sheet(&[(0.02, 0.78), (0.6, 0.78)], STEEL);
        }
        Pic::FlangeInside | Pic::FlangeOutside | Pic::FlangeBend => {
            // The dashed line is the edge.
            let x = match pic { Pic::FlangeInside => 0.56, Pic::FlangeOutside => 0.72, _ => 0.86 };
            let mut v = vec![(0.02, 0.8), (x - 0.18, 0.8)];
            v.extend(arc((x - 0.18, 0.62), 0.18, 0.18, 90.0, 0.0));
            v.push((x, 0.12));
            g.sheet(&v, GOLD);
            g.sheet(&[(0.02, 0.8), (x - 0.18, 0.8)], STEEL);
            g.dash(&[(0.64, 0.02), (0.64, 0.98)], RED);
        }
        Pic::SharpOuter | Pic::SharpInner | Pic::SharpTangent => {
            let mut v = vec![(0.02, 0.78), (0.42, 0.78)];
            v.extend(arc((0.42, 0.52), 0.26, 0.26, 90.0, 0.0));
            v.push((0.68, 0.1));
            g.sheet(&v, STEEL);
            let y = match pic { Pic::SharpOuter => 0.87, Pic::SharpInner => 0.69, _ => 0.52 };
            match pic {
                Pic::SharpOuter => g.dash(&[(0.4, 0.87), (0.77, 0.87), (0.77, 0.5)], RED),
                Pic::SharpInner => g.dash(&[(0.4, 0.69), (0.59, 0.69), (0.59, 0.5)], RED),
                _ => g.path(&[(0.56, 0.52), (0.8, 0.52)], 1.4, RED),
            }
            g.dot(match pic { Pic::SharpOuter => (0.77, 0.87), Pic::SharpInner => (0.59, 0.69), _ => (0.68, 0.52) }, 0.05, RED);
            g.dim((0.92, 0.08), (0.92, y), BLUE);
        }
        Pic::ReliefRect | Pic::ReliefObround | Pic::ReliefTear => {
            // The sheet from above, its flange running to the right.
            g.rect((0.06, 0.36), (0.94, 0.94), STEEL);
            g.rect((0.42, 0.06), (0.94, 0.42), GOLD);
            match pic {
                Pic::ReliefRect => {
                    g.fill(&[(0.27, 0.3), (0.42, 0.3), (0.42, 0.66), (0.27, 0.66)], Color32::WHITE);
                    g.path(&[(0.27, 0.36), (0.27, 0.66), (0.42, 0.66), (0.42, 0.36)], 2.0, BLUE);
                }
                Pic::ReliefObround => {
                    let mut v = vec![(0.25, 0.3), (0.25, 0.58)];
                    v.extend(arc((0.335, 0.58), 0.085, 0.085, 180.0, 0.0));
                    v.push((0.42, 0.3));
                    g.fill(&v, Color32::WHITE);
                    v[0].1 = 0.36;
                    let last = v.len() - 1;
                    v[last].1 = 0.36;
                    g.path(&v, 2.0, BLUE);
                }
                _ => g.path(&[(0.42, 0.36), (0.42, 0.66)], 2.4, BLUE),
            }
        }
        Pic::SideFirst | Pic::SideBoth | Pic::SideSecond => {
            let (a, b) = match pic { Pic::SideFirst => (0.14, 0.5), Pic::SideBoth => (0.3, 0.7), _ => (0.5, 0.86) };
            g.rect((a, 0.14), (b, 0.86), GOLD);
            g.path(&[(0.5, 0.02), (0.5, 0.98)], 2.4, BLUE);
        }
        Pic::RibParallel => {
            g.area(&[(0.06, 0.06), (0.24, 0.06), (0.24, 0.76), (0.94, 0.76), (0.94, 0.94), (0.06, 0.94)], STEEL);
            g.area(&[(0.24, 0.14), (0.86, 0.76), (0.24, 0.76)], GOLD);
            g.path(&[(0.24, 0.14), (0.86, 0.76)], 2.6, BLUE);
            g.arrow((0.84, 0.16), (0.44, 0.56), RED);
        }
        Pic::RibNormal => {
            g.cuboid((0., 1.), (0., 1.), (-0.36, -0.18), STEELS);
            g.cuboid((0.08, 0.92), (0.4, 0.6), (-0.18, 0.12), GOLDS);
            g.path(&[iso(0.08, 0.5, 0.12), iso(0.92, 0.5, 0.12)], 2.4, BLUE);
            g.arrow((0.56, 0.02), (0.56, 0.4), RED);
        }
        Pic::GussetTriangle | Pic::GussetPolygon => {
            g.area(&[(0.06, 0.06), (0.24, 0.06), (0.24, 0.76), (0.94, 0.76), (0.94, 0.94), (0.06, 0.94)], STEEL);
            if pic == Pic::GussetTriangle {
                g.area(&[(0.24, 0.18), (0.82, 0.76), (0.24, 0.76)], GOLD);
            } else {
                g.area(&[(0.24, 0.18), (0.42, 0.18), (0.82, 0.58), (0.82, 0.76), (0.24, 0.76)], GOLD);
            }
        }
        Pic::AtStart | Pic::AtMiddle | Pic::AtEnd => {
            let x = match pic { Pic::AtStart => 0.18, Pic::AtMiddle => 0.5, _ => 0.82 };
            g.rect((0.04, 0.62), (0.96, 0.84), STEEL);
            g.rect((x - 0.1, 0.24), (x + 0.1, 0.62), GOLD);
            for q in [0.08, 0.5, 0.92] {
                g.circle((q, 0.73), 0.045, Color32::WHITE, 1.0, INK);
            }
            g.dot((match pic { Pic::AtStart => 0.08, Pic::AtMiddle => 0.5, _ => 0.92 }, 0.73), 0.065, RED);
        }
        Pic::CapOut | Pic::CapIn => {
            // A tube cut open, its end at the top.
            g.rect((0.16, 0.34), (0.32, 0.96), STEEL);
            g.rect((0.68, 0.34), (0.84, 0.96), STEEL);
            if pic == Pic::CapOut {
                g.rect((0.16, 0.18), (0.84, 0.34), GOLD);
                g.arrow((0.5, 0.5), (0.5, 0.02), BLUE);
            } else {
                g.rect((0.32, 0.34), (0.68, 0.5), GOLD);
                g.arrow((0.5, 0.06), (0.5, 0.84), BLUE);
            }
        }
        Pic::CornerSharp => g.rect((0.14, 0.14), (0.86, 0.86), GOLD),
        Pic::CornerCut => g.area(&[(0.36, 0.14), (0.64, 0.14), (0.86, 0.36), (0.86, 0.64), (0.64, 0.86), (0.36, 0.86), (0.14, 0.64), (0.14, 0.36)], GOLD),
        Pic::CornerRound => {
            let v: Vec<P> = [(0.62, 0.38, -90.0), (0.62, 0.62, 0.0), (0.38, 0.62, 90.0), (0.38, 0.38, 180.0)].iter().flat_map(|(x, y, a)| arc((*x, *y), 0.24, 0.24, *a, *a + 90.0)).collect();
            g.area(&v, GOLD);
        }
        Pic::Miter => {
            g.area(&[(0.08, 0.1), (0.96, 0.1), (0.96, 0.36), (0.34, 0.36)], AZURE);
            g.area(&[(0.08, 0.1), (0.34, 0.36), (0.34, 0.96), (0.08, 0.96)], GOLD);
        }
        Pic::Butt1 => {
            g.rect((0.08, 0.1), (0.96, 0.36), AZURE);
            g.rect((0.08, 0.36), (0.34, 0.96), GOLD);
        }
        Pic::Butt2 => {
            g.rect((0.34, 0.1), (0.96, 0.36), AZURE);
            g.rect((0.08, 0.1), (0.34, 0.96), GOLD);
        }
        Pic::NoCorner => {
            g.rect((0.21, 0.1), (0.96, 0.36), AZURE);
            g.rect((0.08, 0.23), (0.34, 0.96), GOLD);
            g.dash(&[(0.21, 0.96), (0.21, 0.23), (0.96, 0.23)], RED);
        }
        Pic::ThreadCut | Pic::ThreadExtrude => {
            // Half of the crests to the left, half to the right.
            let (inner, outer) = (0.3, 0.14);
            let teeth = |x: f32, s: f32| -> Vec<P> { (0..4).flat_map(|i| { let y = 0.24 + i as f32 * 0.18; [(0.5 + s * x, y), (0.5 + s * outer_of(pic, inner, outer), y + 0.09), (0.5 + s * x, y + 0.18)] }).collect() };
            fn outer_of(pic: Pic, inner: f32, outer: f32) -> f32 {
                if pic == Pic::ThreadCut { inner - outer * 0.9 } else { inner - 0.06 + outer }
            }
            if pic == Pic::ThreadCut {
                let mut v = vec![(0.2, 0.06), (0.8, 0.06)];
                v.extend(teeth(0.3, 1.0));
                let mut l = teeth(0.3, -1.0);
                l.reverse();
                v.extend(l);
                g.area(&v, STEEL);
                g.path(&teeth(0.3, 1.0), 2.2, GOLD_DARK);
                g.path(&teeth(0.3, -1.0), 2.2, GOLD_DARK);
            } else {
                g.rect((0.26, 0.06), (0.74, 0.96), STEEL);
                for i in 0..4 {
                    let y = 0.24 + i as f32 * 0.18;
                    for s in [1.0, -1.0] {
                        g.area(&[(0.5 + s * 0.24, y), (0.5 + s * 0.42, y + 0.09), (0.5 + s * 0.24, y + 0.18)], GOLD);
                    }
                }
            }
        }
        Pic::HandRight | Pic::HandLeft => {
            g.rect((0.24, 0.06), (0.76, 0.94), STEEL);
            let s = if pic == Pic::HandRight { 1.0 } else { -1.0 };
            for i in 0..4 {
                let y = 0.2 + i as f32 * 0.2;
                g.path(&[(0.5 - s * 0.26, y + 0.07), (0.5 + s * 0.26, y - 0.07)], 2.6, BLUE);
            }
        }
        Pic::EndLength | Pic::EndTurns => {
            g.rect((0.12, 0.06), (0.5, 0.94), STEEL);
            for i in 0..4 {
                let y = 0.18 + i as f32 * 0.15;
                g.path(&[(0.12, y + 0.05), (0.5, y - 0.05)], 1.8, GOLD_DARK);
            }
            if pic == Pic::EndLength {
                g.dim((0.74, 0.1), (0.74, 0.7), BLUE);
            } else {
                g.bent_arrow(&arc((0.75, 0.4), 0.18, 0.2, -200.0, 100.0), BLUE);
            }
        }
        Pic::HelixTaper => {
            g.dash(&[(0.5, 0.02), (0.5, 0.98)], STEEL_DARK);
            g.path(&wave(72, |t| { let a = t * 4.0 * std::f32::consts::TAU; (0.5 + (0.14 + 0.28 * t) * a.cos(), 0.12 + 0.74 * t + 0.06 * a.sin()) }), 2.0, BLUE);
        }
        Pic::HelixFlat => g.path(&wave(80, |t| { let a = t * 3.0 * std::f32::consts::TAU; (0.5 + (0.04 + 0.4 * t) * a.cos(), 0.5 + (0.04 + 0.4 * t) * a.sin()) }), 2.0, BLUE),
        Pic::Clockwise | Pic::Counter => {
            let (a, b) = if pic == Pic::Clockwise { (-215.0, 60.0) } else { (35.0, -240.0) };
            g.bent_arrow(&arc((0.5, 0.52), 0.34, 0.34, a, b), BLUE);
            g.dot((0.5, 0.52), 0.05, INK);
        }
        Pic::Add | Pic::Subtract | Pic::Common => {
            let (a, b, c, d) = (0.08, 0.36, 0.64, 0.92);
            let one = [(a, a), (c, a), (c, c), (a, c)];
            let two = [(b, b), (d, b), (d, d), (b, d)];
            match pic {
                Pic::Add => g.area(&[(a, a), (c, a), (c, b), (d, b), (d, d), (b, d), (b, c), (a, c)], GOLD),
                Pic::Subtract => {
                    g.area(&[(a, a), (c, a), (c, b), (b, b), (b, c), (a, c)], GOLD);
                    g.dash(&[(c, b), (d, b), (d, d), (b, d), (b, c)], RED);
                }
                _ => {
                    g.fill(&one, STEEL_TOP);
                    g.fill(&two, STEEL_TOP);
                    g.ring(&one, 1.0, STEEL_DARK);
                    g.ring(&two, 1.0, STEEL_DARK);
                    g.rect((b, b), (c, c), GOLD);
                }
            }
        }
        Pic::DeleteBodies | Pic::KeepBodies => {
            g.cuboid((0.06, 0.94), (0.06, 0.94), (-0.5, 0.2), if pic == Pic::KeepBodies { GOLDS } else { STEELS });
            if pic == Pic::DeleteBodies {
                for s in [[(0.52, 0.52), (0.94, 0.94)], [(0.94, 0.52), (0.52, 0.94)]] {
                    g.path(&s, 5.2, Color32::WHITE);
                }
                for s in [[(0.52, 0.52), (0.94, 0.94)], [(0.94, 0.52), (0.52, 0.94)]] {
                    g.path(&s, 3.2, RED);
                }
            } else {
                let v = [(0.5, 0.74), (0.66, 0.9), (0.95, 0.54)];
                g.path(&v, 5.2, Color32::WHITE);
                g.path(&v, 3.2, GREEN);
            }
        }
        Pic::Centroid | Pic::Origin => {
            g.rect((0.28, 0.24), (0.76, 0.72), GOLD);
            if pic == Pic::Centroid {
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    g.arrow((0.52 + x * 0.2, 0.48 + y * 0.2), (0.52 + x * 0.44, 0.48 + y * 0.44), BLUE);
                }
                g.dot((0.52, 0.48), 0.07, RED);
            } else {
                g.arrow((0.12, 0.88), (0.96, 0.88), RED);
                g.arrow((0.12, 0.88), (0.12, 0.04), GREEN);
                g.dot((0.12, 0.88), 0.07, INK);
            }
        }
        Pic::FaceDelete | Pic::FacePatch => {
            g.cuboid((0., 1.), (0., 1.), (-0.5, 0.12), STEELS);
            let q = [iso(0., 0., 0.12), iso(1., 0., 0.12), iso(1., 1., 0.12), iso(0., 1., 0.12)];
            if pic == Pic::FacePatch {
                g.area(&q, GOLD);
            } else {
                // Open at the top: the insides of the far walls.
                g.fill(&q, Color32::from_rgb(112, 122, 140));
                g.fill(&[q[0], q[1], iso(1., 1., 0.12), iso(1., 1., 0.12)], STEEL_DARK);
                g.path(&[q[0], q[2]], 1.0, INK);
                g.ring(&q, 2.0, RED);
            }
        }
        Pic::FaceOffset | Pic::FaceMove | Pic::FaceTurn => {
            g.cuboid((0., 1.), (0., 1.), (-0.5, -0.12), STEELS);
            let q = [iso(0., 0., -0.12), iso(1., 0., -0.12), iso(1., 1., -0.12), iso(0., 1., -0.12)];
            g.area(&q, GOLD);
            match pic {
                Pic::FaceOffset => g.arrow((0.5, 0.56), (0.5, 0.04), BLUE),
                Pic::FaceMove => {
                    g.arrow((0.5, 0.56), (0.5, 0.06), BLUE);
                    g.arrow((0.5, 0.56), (0.92, 0.38), RED);
                    g.arrow((0.5, 0.56), (0.08, 0.38), GREEN);
                }
                _ => {
                    g.dash(&[(0.5, 0.02), (0.5, 0.58)], INK);
                    g.bent_arrow(&arc((0.5, 0.3), 0.34, 0.14, 200.0, -50.0), BLUE);
                }
            }
        }
        Pic::ToolKeep | Pic::ToolRemove => {
            if pic == Pic::ToolKeep {
                g.area(&arc((0.5, 0.26), 0.24, 0.42, 0.0, 180.0), AZURE);
            } else {
                g.dash(&arc((0.5, 0.26), 0.24, 0.42, 0.0, 180.0), STEEL_DARK);
            }
            let mut v = vec![(0.02, 0.36), (0.14, 0.36)];
            v.extend(arc((0.5, 0.36), 0.32, 0.46, 180.0, 0.0));
            v.extend([(0.86, 0.36), (0.98, 0.36)]);
            g.sheet(&v, GOLD);
        }
        Pic::RuledTangent | Pic::RuledNormal | Pic::RuledPlane => {
            let v = arc((0.12, 0.9), 0.56, 0.56, -90.0, -28.0);
            let e = v[v.len() - 1];
            g.sheet(&v, STEEL);
            let to = match pic { Pic::RuledTangent => (e.0 + 0.16, e.1 + 0.3), Pic::RuledNormal => (e.0 + 0.32, e.1 - 0.17), _ => (e.0, e.1 - 0.48) };
            g.path(&[e, to], 4.4, INK);
            g.path(&[e, to], 2.6, GOLD);
            if pic == Pic::RuledPlane {
                g.path(&[(0.04, 0.95), (0.96, 0.95)], 1.8, BLUE);
                g.dash(&[e, (e.0, 0.95)], BLUE);
            }
        }
        Pic::ExtendSame | Pic::ExtendLinear => {
            g.sheet(&arc((0.1, 1.0), 0.72, 0.72, -90.0, -38.0), STEEL);
            let e = arc((0.1, 1.0), 0.72, 0.72, -90.0, -38.0);
            let from = e[e.len() - 1];
            if pic == Pic::ExtendSame {
                g.sheet(&arc((0.1, 1.0), 0.72, 0.72, -38.0, -4.0), GOLD);
            } else {
                g.sheet(&[from, (from.0 + 0.28, from.1 + 0.358)], GOLD);
                g.dash(&arc((0.1, 1.0), 0.72, 0.72, -38.0, -4.0), STEEL_DARK);
            }
        }
        Pic::FillHoles | Pic::FillEdges => {
            let v = [(0.12, 0.2), (0.7, 0.12), (0.9, 0.86), (0.16, 0.8)];
            if pic == Pic::FillHoles {
                g.area(&v, STEEL);
                g.circle((0.48, 0.5), 0.17, GOLD, 1.8, BLUE);
            } else {
                g.rect((0.06, 0.06), (0.94, 0.94), GOLD);
                g.area(&v, STEEL);
                g.circle((0.48, 0.5), 0.17, GOLD, 1.0, INK);
            }
        }
        Pic::DeformPoint => {
            g.sheet(&wave(30, |t| (0.04 + 0.92 * t, 0.8 - 0.4 * (-((t - 0.5) * 6.0).powi(2)).exp())), GOLD);
            g.arrow((0.5, 0.76), (0.5, 0.06), BLUE);
        }
        Pic::DeformCurve => {
            g.path(&[(0.06, 0.84), (0.94, 0.84)], 2.4, STEEL_DARK);
            g.path(&wave(30, |t| (0.06 + 0.88 * t, 0.34 - 0.16 * (t * std::f32::consts::TAU).sin())), 2.8, GOLD_DARK);
            for x in [0.28, 0.72] {
                g.arrow((x, 0.8), (x, if x < 0.5 { 0.26 } else { 0.56 }), BLUE);
            }
        }
        Pic::StiffLow | Pic::StiffMid | Pic::StiffHigh => {
            let k = match pic { Pic::StiffLow => 9.0, Pic::StiffMid => 5.0, _ => 2.8 };
            g.sheet(&wave(40, |t| (0.04 + 0.92 * t, 0.84 - 0.6 * (-((t - 0.5) * k).powi(2)).exp())), GOLD);
        }
        Pic::Bend => {
            g.path(&arc((0.5, 0.92), 0.38, 0.56, 190.0, 350.0), 10.0, INK);
            g.path(&arc((0.5, 0.92), 0.38, 0.56, 190.0, 350.0), 7.6, GOLD);
            g.dash(&[(0.02, 0.14), (0.98, 0.14)], STEEL_DARK);
        }
        Pic::Twist => {
            let half = std::f32::consts::PI;
            let (a, b) = (wave(24, |t| (0.06 + 0.88 * t, 0.5 + 0.28 * (t * 2.0 * half).cos())), wave(24, |t| (0.06 + 0.88 * t, 0.5 - 0.28 * (t * 2.0 * half).cos())));
            for i in 0..24 {
                let c = if a[i].1 + a[i + 1].1 > b[i].1 + b[i + 1].1 { GOLD } else { GOLD_DARK };
                g.fill(&[a[i], a[i + 1], b[i + 1], b[i]], c);
            }
            g.path(&a, 1.4, INK);
            g.path(&b, 1.4, INK);
            for x in [0, 24] {
                g.path(&[a[x], b[x]], 1.4, INK);
            }
        }
        Pic::Taper => {
            g.area(&[(0.1, 0.12), (0.9, 0.36), (0.9, 0.64), (0.1, 0.88)], GOLD);
            g.dash(&[(0.1, 0.12), (0.9, 0.12), (0.9, 0.34)], STEEL_DARK);
            g.dash(&[(0.1, 0.88), (0.9, 0.88), (0.9, 0.66)], STEEL_DARK);
        }
        Pic::Stretch => {
            g.rect((0.26, 0.3), (0.74, 0.7), GOLD);
            g.arrow((0.68, 0.5), (0.99, 0.5), BLUE);
            g.arrow((0.32, 0.5), (0.01, 0.5), BLUE);
        }
        Pic::HoldMiddle | Pic::HoldFirst | Pic::HoldSecond => {
            g.rect((0.06, 0.42), (0.94, 0.68), STEEL);
            for x in [0.2, 0.8] {
                g.dash(&[(x, 0.12), (x, 0.96)], BLUE);
            }
            let x = match pic { Pic::HoldMiddle => 0.5, Pic::HoldFirst => 0.2, _ => 0.8 };
            g.area(&[(x - 0.12, 0.1), (x + 0.12, 0.1), (x, 0.4)], RED);
        }
        Pic::Louver => {
            g.sheet(&[(0.02, 0.72), (0.98, 0.72)], STEEL);
            g.sheet(&wave(16, |t| (0.2 + 0.56 * t, 0.7 - 0.42 * (t * std::f32::consts::FRAC_PI_2).sin())), GOLD);
        }
        Pic::Bead => {
            let mut v = vec![(0.02, 0.72), (0.26, 0.72)];
            v.extend(arc((0.5, 0.72), 0.24, 0.32, 180.0, 360.0));
            v.extend([(0.74, 0.72), (0.98, 0.72)]);
            g.sheet(&v, GOLD);
            g.sheet(&[(0.02, 0.72), (0.22, 0.72)], STEEL);
            g.sheet(&[(0.78, 0.72), (0.98, 0.72)], STEEL);
        }
        Pic::Dimple => {
            g.cuboid((0., 1.), (0., 1.), (-0.34, -0.16), STEELS);
            let c = g.at((0.5, 0.58));
            g.p.add(Shape::ellipse_filled(c, vec2(g.k(0.24), g.k(0.13)), GOLD_DARK));
            g.fill(&arc((0.5, 0.58), 0.24, 0.3, 180.0, 360.0), GOLD);
            g.path(&arc((0.5, 0.58), 0.24, 0.3, 180.0, 360.0), 1.0, INK);
            g.path(&arc((0.5, 0.58), 0.24, 0.13, 0.0, 180.0), 1.0, INK);
        }
        Pic::OwnForm => {
            g.cuboid((0.16, 0.84), (0.16, 0.84), (-0.05, 0.3), GOLDS);
            g.arrow((0.5, 0.62), (0.5, 0.98), BLUE);
        }
        Pic::FillPerforation | Pic::FillCircles | Pic::FillSquares | Pic::FillPolygons => {
            g.rect((0.04, 0.04), (0.96, 0.96), STEEL_TOP);
            let mut at = vec![];
            match pic {
                Pic::FillPerforation => {
                    for (i, y) in [0.2, 0.4, 0.6, 0.8].iter().enumerate() {
                        let n = if i % 2 == 0 { 4 } else { 3 };
                        at.extend((0..n).map(|k| (0.5 + (k as f32 - (n - 1) as f32 / 2.0) * 0.22, *y)));
                    }
                }
                Pic::FillCircles => {
                    at.push((0.5, 0.5));
                    at.extend((0..6).map(|i| { let a = (i as f32 * 60.0).to_radians(); (0.5 + 0.17 * a.cos(), 0.5 + 0.17 * a.sin()) }));
                    at.extend((0..12).map(|i| { let a = (i as f32 * 30.0).to_radians(); (0.5 + 0.35 * a.cos(), 0.5 + 0.35 * a.sin()) }));
                }
                Pic::FillSquares => {
                    for (d, n) in [(0.17, 1), (0.34, 2)] {
                        for s in 0..4 {
                            for k in 0..2 * n {
                                let t = -d + d * k as f32 / n as f32;
                                at.push([(0.5 + t, 0.5 - d), (0.5 + d, 0.5 + t), (0.5 - t, 0.5 + d), (0.5 - d, 0.5 - t)][s]);
                            }
                        }
                    }
                    at.push((0.5, 0.5));
                }
                _ => {
                    at.push((0.5, 0.5));
                    for (d, n) in [(0.19, 1), (0.38, 2)] {
                        let h = hexagon((0.5, 0.5), d);
                        for s in 0..6 {
                            let (a, b) = (h[s], h[(s + 1) % 6]);
                            at.extend((0..n).map(|k| { let t = k as f32 / n as f32; (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) }));
                        }
                    }
                }
            }
            for q in at {
                g.dot(q, 0.055, BLUE);
            }
        }
        Pic::SeedCircle => g.circle((0.5, 0.5), 0.34, GOLD, 1.0, INK),
        Pic::SeedSquare => g.rect((0.18, 0.18), (0.82, 0.82), GOLD),
        Pic::SeedDiamond => g.area(&[(0.5, 0.06), (0.88, 0.5), (0.5, 0.94), (0.12, 0.5)], GOLD),
        Pic::SeedPolygon => g.area(&hexagon((0.5, 0.5), 0.4), GOLD),
        Pic::SeedFeature => {
            g.cuboid((0., 1.), (0., 1.), (-0.36, -0.16), STEELS);
            g.cuboid((0.28, 0.72), (0.28, 0.72), (-0.16, 0.2), GOLDS);
        }
        Pic::SeedCut => {
            g.cuboid((0., 1.), (0., 1.), (-0.3, -0.05), STEELS);
            let v = arc((0.5, 0.555), 0.23, 0.12, 0.0, 360.0);
            g.fill(&v, Color32::from_rgb(92, 102, 120));
            g.fill(&arc((0.5, 0.6), 0.2, 0.075, 0.0, 180.0), GOLD);
            g.path(&v, 1.2, INK);
        }
        Pic::ProfileSketch | Pic::ProfileCircle => {
            let v = wave(20, |t| (0.2 + 0.7 * t, 0.7 - 0.52 * t * t));
            if pic == Pic::ProfileCircle {
                g.path(&v, 9.4, INK);
                g.path(&v, 7.2, GOLD);
                g.circle((0.2, 0.7), 0.15, GOLD_TOP, 1.6, BLUE);
            } else {
                g.path(&v, 2.4, BLUE);
                g.area(&[(0.06, 0.54), (0.34, 0.62), (0.34, 0.94), (0.06, 0.86)], GOLD);
            }
        }
        Pic::PathFollow | Pic::PathConstant => {
            let at = |t: f32| -> P { let a = (200.0 + 140.0 * t).to_radians(); (0.5 + 0.38 * a.cos(), 0.84 + 0.6 * a.sin()) };
            g.path(&wave(24, at), 2.0, BLUE);
            for i in 0..5 {
                let q = at(i as f32 / 4.0);
                let a = if pic == Pic::PathFollow { (200.0 + 140.0 * i as f32 / 4.0).to_radians() } else { -90f32.to_radians() };
                let d = (0.14 * a.cos(), 0.14 * a.sin());
                g.path(&[(q.0 - d.0, q.1 - d.1), (q.0 + d.0, q.1 + d.1)], 3.6, GOLD_DARK);
            }
        }
        Pic::OnFaces => {
            let top = wave(20, |t| (0.04 + 0.7 * t, 0.62 + 0.1 * (t * std::f32::consts::TAU).sin()));
            let near = moved(&top, (0.22, 0.24));
            let v: Vec<P> = top.iter().chain(near.iter().rev()).copied().collect();
            g.fill(&v, STEEL);
            for l in [&top[..], &near[..], &[top[0], near[0]], &[top[20], near[20]]] {
                g.path(l, 1.0, INK);
            }
            g.path(&moved(&top, (0.11, 0.12)), 2.6, GOLD_DARK);
            g.path(&[(0.14, 0.12), (0.84, 0.12)], 2.2, BLUE);
            g.arrow((0.34, 0.18), (0.34, 0.6), RED);
            g.arrow((0.68, 0.18), (0.68, 0.56), RED);
        }
        Pic::OnSketch => {
            g.area(&[(0.06, 0.12), (0.5, 0.3), (0.5, 0.96), (0.06, 0.78)], Color32::from_rgb(206, 224, 250));
            g.area(&[(0.94, 0.12), (0.5, 0.3), (0.5, 0.96), (0.94, 0.78)], Color32::from_rgb(180, 206, 244));
            g.path(&[(0.14, 0.66), (0.24, 0.36), (0.44, 0.52)], 1.8, BLUE);
            g.path(&[(0.86, 0.66), (0.72, 0.6), (0.58, 0.44)], 1.8, BLUE);
            g.path(&wave(16, |t| (0.28 + 0.46 * t, 0.86 - 0.7 * t + 0.1 * (t * std::f32::consts::TAU).sin())), 3.0, GOLD_DARK);
        }
        Pic::Bore | Pic::Sink | Pic::Plain => {
            // A plate cut through its hole.
            let l: Vec<P> = match pic {
                Pic::Bore => vec![(0.04, 0.12), (0.2, 0.12), (0.2, 0.42), (0.36, 0.42), (0.36, 0.92), (0.04, 0.92)],
                Pic::Sink => vec![(0.04, 0.12), (0.12, 0.12), (0.36, 0.42), (0.36, 0.92), (0.04, 0.92)],
                _ => vec![(0.04, 0.12), (0.34, 0.12), (0.34, 0.92), (0.04, 0.92)],
            };
            let m: Vec<P> = l.iter().map(|q| (1.0 - q.0, q.1)).collect();
            let n = l.len();
            // The wall behind the cut.
            let mut hole: Vec<P> = l[1..n - 1].to_vec();
            hole.extend(m[1..n - 1].iter().rev());
            g.fill(&hole, Color32::from_rgb(214, 230, 250));
            g.area(&l, GOLD);
            g.area(&m, GOLD);
            g.path(&[l[1], m[1]], 1.0, INK);
            g.path(&[l[n - 2], m[n - 2]], 1.0, INK);
            if n > 4 {
                g.path(&[l[n - 3], m[n - 3]], 1.0, INK);
            }
            g.dash(&[(0.5, 0.0), (0.5, 1.0)], RED);
        }
        Pic::CapArcs | Pic::CapLines => {
            g.path(&[(0.28, 0.5), (0.72, 0.5)], 2.0, STEEL_DARK);
            if pic == Pic::CapArcs {
                let mut v = arc((0.72, 0.5), 0.24, 0.24, -90.0, 90.0);
                v.extend(arc((0.28, 0.5), 0.24, 0.24, 90.0, 270.0));
                g.ring(&v, 2.2, BLUE);
            } else {
                g.ring(&[(0.28, 0.26), (0.72, 0.26), (0.72, 0.74), (0.28, 0.74)], 2.2, BLUE);
            }
        }
        Pic::Inscribed | Pic::Circumscribed => {
            let d = if pic == Pic::Inscribed { 0.42 } else { 0.42 * 0.866 };
            g.ring(&hexagon((0.5, 0.5), 0.42), 2.2, BLUE);
            g.dash(&arc((0.5, 0.5), d, d, 0.0, 360.0), RED);
        }
        Pic::BySpacing | Pic::ByReference => {
            for (i, x) in [0.06, 0.38, 0.7].iter().enumerate() {
                g.rect((*x, 0.18), (*x + 0.2, 0.46), if i == 0 { STEEL } else { GOLD });
            }
            if pic == Pic::BySpacing {
                g.dim((0.16, 0.72), (0.48, 0.72), BLUE);
                g.dim((0.48, 0.72), (0.8, 0.72), BLUE);
            } else {
                g.path(&[(0.96, 0.04), (0.96, 0.96)], 2.4, RED);
                g.arrow((0.1, 0.72), (0.92, 0.72), BLUE);
            }
        }
        Pic::CurveStart | Pic::CurveEnd => {
            let v = wave(20, |t| (0.16 + 0.68 * t, 0.72 - 0.44 * t + 0.14 * (t * std::f32::consts::TAU).sin()));
            let (x, y) = if pic == Pic::CurveStart { v[0] } else { v[20] };
            g.area(&[(x - 0.1, y - 0.1), (x + 0.1, y - 0.24), (x + 0.1, y + 0.1), (x - 0.1, y + 0.24)], AZURE);
            g.path(&v, 2.6, GOLD_DARK);
            g.dot((x, y), 0.05, RED);
        }
        Pic::Lip | Pic::Groove => {
            if pic == Pic::Lip {
                g.rect((0.24, 0.42), (0.76, 0.96), STEEL);
                g.rect((0.24, 0.08), (0.5, 0.42), GOLD);
            } else {
                g.area(&[(0.24, 0.96), (0.24, 0.42), (0.5, 0.42), (0.5, 0.08), (0.76, 0.08), (0.76, 0.96)], STEEL);
                g.path(&[(0.24, 0.42), (0.5, 0.42), (0.5, 0.08)], 2.8, GOLD_DARK);
            }
        }
        Pic::ReachLength | Pic::ReachPoint | Pic::ReachSurface => {
            g.sheet(&[(0.02, 0.62), (0.42, 0.62)], STEEL);
            g.sheet(&[(0.42, 0.62), (0.8, 0.62)], GOLD);
            match pic {
                Pic::ReachLength => g.dim((0.42, 0.3), (0.82, 0.3), BLUE),
                Pic::ReachPoint => g.circle((0.84, 0.62), 0.09, RED, 1.0, INK),
                _ => g.path(&[(0.86, 0.1), (0.86, 0.94)], 3.0, BLUE),
            }
        }
        Pic::SegmentPoints | Pic::SegmentParts => {
            if pic == Pic::SegmentPoints {
                g.path(&[(0.04, 0.5), (0.96, 0.5)], 2.2, BLUE);
                for x in [0.27, 0.5, 0.73] {
                    g.circle((x, 0.5), 0.09, GOLD, 1.0, INK);
                }
            } else {
                for (i, c) in [BLUE, GOLD_DARK, BLUE].into_iter().enumerate() {
                    let x = 0.04 + 0.32 * i as f32;
                    g.dim((x + 0.02, 0.5), (x + 0.26, 0.5), c);
                }
            }
        }
        Pic::TrimOne | Pic::TrimMutual => {
            g.sheet(&[(0.04, 0.6), (0.5, 0.6)], GOLD);
            g.dash(&[(0.58, 0.6), (0.98, 0.6)], RED);
            if pic == Pic::TrimOne {
                g.sheet(&[(0.5, 0.06), (0.5, 0.96)], STEEL);
            } else {
                g.sheet(&[(0.5, 0.06), (0.5, 0.62)], GOLD);
                g.dash(&[(0.5, 0.7), (0.5, 0.98)], RED);
            }
        }
        Pic::KeepOne | Pic::KeepOther | Pic::KeepAll => {
            let (a, b) = (pic != Pic::KeepOther, pic != Pic::KeepOne);
            for (on, l, r) in [(a, [(0.04, 0.24), (0.44, 0.24)], [(0.44, 0.8), (0.04, 0.8)]), (b, [(0.56, 0.24), (0.96, 0.24)], [(0.96, 0.8), (0.56, 0.8)])] {
                let v = [l[0], l[1], r[0], r[1]];
                if on {
                    g.area(&v, GOLD);
                } else {
                    g.dash(&[v[0], v[1], v[2], v[3], v[0]], STEEL_DARK);
                }
            }
            g.path(&[(0.5, 0.06), (0.5, 0.96)], 2.0, BLUE);
        }
        Pic::FlangeSharp | Pic::FlangeTangent => {
            // Past a right angle, leaning back over the sheet.
            let v: Vec<P> = [(0.02, 0.8), (0.4, 0.8)].into_iter().chain(arc((0.4, 0.58), 0.22, 0.22, 90.0, -30.0)).chain([(0.38, 0.1)]).collect();
            g.sheet(&v, GOLD);
            g.sheet(&[(0.02, 0.8), (0.4, 0.8)], STEEL);
            if pic == Pic::FlangeTangent {
                g.dash(&[(0.71, 0.02), (0.71, 0.98)], RED);
            } else {
                g.dash(&[(0.4, 0.89), (0.95, 0.89), (0.5, 0.1)], BLUE);
                g.dot((0.93, 0.88), 0.07, RED);
            }
        }
        Pic::Explicit | Pic::Parametric => {
            g.arrow((0.1, 0.9), (0.98, 0.9), INK);
            g.arrow((0.1, 0.9), (0.1, 0.02), INK);
            if pic == Pic::Explicit {
                g.path(&wave(24, |t| (0.12 + 0.76 * t, 0.52 - 0.26 * (t * std::f32::consts::TAU).sin())), 2.4, BLUE);
                g.text((0.78, 0.2), "y", 0.34, INK);
            } else {
                g.path(&wave(48, |t| { let a = t * 1.9 * std::f32::consts::TAU; (0.48 + (0.05 + 0.27 * t) * a.cos(), 0.52 + (0.05 + 0.27 * t) * a.sin()) }), 2.4, BLUE);
                g.text((0.9, 0.18), "t", 0.34, INK);
            }
        }
    }
}

/// Two bold arrows opposite each other: Reverse Direction.
pub fn paint_flip(painter: &Painter, rect: Rect, enabled: bool) {
    let g = Pen { p: painter, r: rect, w: (rect.width() / 22.0).max(0.8) };
    let grey = |c: Color32| if enabled { c } else { Color32::from_rgb(190, 194, 202) };
    let up = [(0.27, 0.02), (0.52, 0.36), (0.37, 0.36), (0.37, 0.84), (0.17, 0.84), (0.17, 0.36), (0.02, 0.36)];
    for (half, fill, edge) in [(false, Color32::from_rgb(52, 126, 236), Color32::from_rgb(18, 70, 160)), (true, Color32::from_rgb(186, 194, 206), Color32::from_rgb(92, 102, 120))] {
        let v: Vec<P> = up.iter().map(|q| if half { (1.0 - q.0, 1.0 - q.1) } else { *q }).collect();
        g.fill(&v, grey(fill));
        g.ring(&v, 1.0, grey(edge));
    }
}

const FRAME: Color32 = Color32::from_rgb(196, 203, 214);
const LIT: Color32 = Color32::from_rgb(204, 228, 247);
const LIT_EDGE: Color32 = Color32::from_rgb(64, 132, 214);

fn frame(ui: &egui::Ui, rect: Rect, on: bool, over: bool) {
    let (fill, edge) = match (on, over) {
        (true, _) => (LIT, Stroke::new(1.4, LIT_EDGE)),
        (_, true) => (Color32::from_rgb(229, 241, 251), Stroke::new(1.0, Color32::from_rgb(140, 186, 230))),
        _ => (Color32::WHITE, Stroke::new(1.0, FRAME)),
    };
    ui.painter().rect(rect, 3.0, fill, edge, StrokeKind::Inside);
}

/// The Reverse Direction button before a list or a box.
pub fn flip_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), egui::Sense::click());
    frame(ui, rect, false, resp.hovered() && ui.is_enabled());
    paint_flip(ui.painter(), Rect::from_center_size(rect.center(), vec2(18.0, 17.0)), ui.is_enabled());
    resp.on_hover_text("Reverse Direction")
}

/// Reverse Direction with its name, on a row of its own: lit while reversed.
pub fn reverse(ui: &mut egui::Ui, on: &mut bool, name: &str) -> egui::Response {
    let mut resp = ui
        .horizontal(|ui| {
            let color = if ui.is_enabled() { Color32::from_rgb(30, 32, 36) } else { Color32::GRAY };
            let text = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(12.5), color);
            let (rect, resp) = ui.allocate_exact_size(vec2(24.0 + 7.0 + text.size().x, 22.0), egui::Sense::click());
            let b = Rect::from_min_size(rect.min, vec2(24.0, 22.0));
            frame(ui, b, *on, resp.hovered() && ui.is_enabled());
            paint_flip(ui.painter(), Rect::from_center_size(b.center(), vec2(18.0, 17.0)), ui.is_enabled());
            ui.painter().galley(pos2(b.right() + 7.0, rect.center().y - text.size().y / 2.0), text, color);
            resp
        })
        .inner;
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp
}

/// One option: its value, picture, name, and what it does ("" if the name
/// says it).
pub type Choice<T> = (T, Pic, &'static str, &'static str);

/// Options as a row of small picture buttons, the name of the chosen one
/// beside them; the others tell theirs under the mouse. True when another
/// one was chosen.
pub fn choices<T: PartialEq + Copy>(ui: &mut egui::Ui, now: &mut T, all: &[Choice<T>]) -> bool {
    const GAP: f32 = 3.0;
    const BUTTON: egui::Vec2 = vec2(28.0, 26.0);
    const ICON: f32 = 21.0;
    let enabled = ui.is_enabled();
    let color = if enabled { Color32::from_rgb(30, 32, 36) } else { Color32::GRAY };
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for c in all {
            let (rect, resp) = ui.allocate_exact_size(BUTTON, egui::Sense::click());
            frame(ui, rect, *now == c.0, resp.hovered() && enabled);
            let mut p = ui.painter().clone();
            if !enabled {
                p.set_opacity(0.4);
            }
            paint(&p, Rect::from_center_size(rect.center(), vec2(ICON, ICON)), c.1);
            let resp = if c.3.is_empty() { resp.on_hover_text(c.2) } else { resp.on_hover_text(format!("{}\n{}", c.2, c.3)) };
            if resp.clicked() && *now != c.0 {
                *now = c.0;
                changed = true;
            }
        }
        // Its name, on two lines if it must.
        if let Some(c) = all.iter().find(|c| c.0 == *now) {
            let w = (ui.available_width() - 4.0).max(40.0);
            let name = ui.painter().layout(c.2.to_string(), FontId::proportional(12.0), color, w);
            let (r, _) = ui.allocate_exact_size(vec2(name.size().x + 4.0, BUTTON.y.max(name.size().y)), egui::Sense::hover());
            ui.painter().galley(pos2(r.left() + 4.0, r.center().y - name.size().y / 2.0), name, color);
        }
    });
    changed
}
