//! The 3D Sketch while it is open, as SolidWorks has it: Line, Centerline,
//! arcs, Circle, Spline and Point on a space plane (Tab: XY, YZ, ZX;
//! Ctrl+click a plane or flat face), Trim, Extend, Convert Entities and
//! Intersection Curve, relations found while drawing and added by hand,
//! Smart Dimension, dragging, and its own undo.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Stroke};
use mendy_document::extra::Extra;
use mendy_document::sketch3d::{E3Kind, Rel3, Report3, Sketch3, State3, circumcenter, spline_curve};
use mendy_document::*;

use crate::state::*;
use crate::view::ViewInfo;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool3 {
    #[default]
    Select,
    Line,
    Centerline,
    Spline,
    Point,
    Dim,
    /// Centerpoint Arc: the center, the start, the end.
    Arc,
    /// From the end of a line or arc, on along it.
    TangentArc,
    /// The start, the end, then a point on the arc.
    Arc3,
    Circle,
    Trim,
    Extend,
    Convert,
    Intersect,
}

impl Tool3 {
    pub fn icon(self) -> Option<crate::icons::Icon> {
        use crate::icons::Icon;
        Some(match self {
            Tool3::Select => return None,
            Tool3::Line => Icon::Line,
            Tool3::Centerline => Icon::Centerline,
            Tool3::Spline => Icon::Spline,
            Tool3::Point => Icon::Point,
            Tool3::Dim => Icon::SmartDim,
            Tool3::Arc => Icon::Arc,
            Tool3::TangentArc => Icon::TangentArc,
            Tool3::Arc3 => Icon::Arc3,
            Tool3::Circle => Icon::Circle,
            Tool3::Trim => Icon::Trim,
            Tool3::Extend => Icon::Extend,
            Tool3::Convert => Icon::Convert,
            Tool3::Intersect => Icon::Curve,
        })
    }
    /// Tools that put points in space (and show the space plane).
    fn draws(self) -> bool {
        matches!(self, Tool3::Line | Tool3::Centerline | Tool3::Spline | Tool3::Point | Tool3::Arc | Tool3::TangentArc | Tool3::Arc3 | Tool3::Circle)
    }
}

/// A thing of the 3D sketch: a point, an entity, a relation or dimension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum S3 {
    Point(usize),
    Entity(usize),
    Relation(usize),
}

/// A drag of points: where each was, and the plane the mouse moves on.
pub struct Drag3 {
    pts: Vec<(usize, DVec3)>,
    grab: DVec3,
    start: Vec2,
    moved: bool,
}

/// The box that changes a dimension.
pub struct Modify {
    pub rel: usize,
    pub value: f64,
    pub at: Vec2,
    /// Made just now: Cancel takes it away again.
    pub fresh: bool,
}

#[derive(Default)]
pub struct Ui3 {
    /// A 3D sketch is open (to notice it opening and closing).
    pub on: bool,
    pub tool: Tool3,
    pub sel: Vec<S3>,
    pub hover: Option<S3>,
    /// The line tool's last point.
    pub last: Option<usize>,
    /// The spline being drawn.
    pub spline: Vec<DVec3>,
    /// The space plane: 0 XY, 1 YZ, 2 ZX.
    pub plane: u8,
    /// Or a plane picked with Ctrl+click: its name and frame.
    pub custom: Option<(String, Frame)>,
    pub drag: Option<Drag3>,
    pub undo: Vec<Sketch3>,
    pub redo: Vec<Sketch3>,
    /// Smart Dimension: what was clicked so far.
    pub dim: Vec<S3>,
    pub modify: Option<Modify>,
    pub report: Report3,
    last_click: Option<(bevy::platform::time::Instant, Vec2)>,
    /// Where dimension texts and relation marks were drawn, to be picked.
    labels: Vec<(usize, egui::Rect)>,
    pub note: String,
    /// The points clicked so far for an arc or circle.
    pub arc: Vec<DVec3>,
    /// And the sketch's own points among them.
    arc_ids: Vec<Option<usize>>,
    /// How far the mouse has turned around a centerpoint arc's center, and
    /// its last angle: the arc goes the way the mouse went.
    turn: f64,
    turn_at: Option<f64>,
    /// A plane to cut the model with, for Intersection Curve (done where the
    /// kernel is at hand).
    pub intersect: Option<Frame>,
}

/// A 3D sketch is the command open.
pub fn active(cad: &Cad) -> bool {
    matches!(cad.pm.as_ref().map(|p| &p.draft), Some(FeatureKind::Extra(Extra::Sketch3d { .. })))
}

pub fn sketch(cad: &Cad) -> Option<&Sketch3> {
    match cad.pm.as_ref().map(|p| &p.draft) {
        Some(FeatureKind::Extra(Extra::Sketch3d { sketch: Some(s), .. })) => Some(s),
        _ => None,
    }
}

/// The open sketch and the state of its tools, apart.
fn parts(cad: &mut Cad) -> Option<(&mut Ui3, &mut Sketch3, &mut bool)> {
    let Cad { s3, pm, .. } = cad;
    let PmState { draft, preview_dirty, .. } = pm.as_mut()?;
    let FeatureKind::Extra(Extra::Sketch3d { sketch: Some(s), .. }) = draft else { return None };
    Some((s3, &mut **s, preview_dirty))
}

/// The old kind of 3D sketch (only points) becomes the new one when opened.
fn ensure(cad: &mut Cad) {
    if let Some(PmState { draft: FeatureKind::Extra(Extra::Sketch3d { pts, breaks, closed, sketch, .. }), .. }) = cad.pm.as_mut() {
        if sketch.is_none() {
            *sketch = Some(Box::new(Sketch3::from_polyline(pts, breaks, *closed)));
            pts.clear();
            breaks.clear();
            *closed = false;
        }
    }
}

/// Each frame: notices the sketch opening (the Sketch tab, the Line tool)
/// and closing.
pub fn tick(cad: &mut Cad) {
    let on = active(cad);
    if on && !cad.s3.on {
        ensure(cad);
        let editing = cad.pm.as_ref().is_some_and(|p| p.editing.is_some());
        cad.s3 = Ui3 { on: true, tool: if editing { Tool3::Select } else { Tool3::Line }, ..default() };
        cad.cm_tab = CmTab::Sketch;
        cad.plugin_tab = None;
        if let Some(s) = sketch(cad) {
            cad.s3.report = s.report();
        }
    } else if !on && cad.s3.on {
        cad.s3 = Ui3::default();
    }
}

/// The plane points land on in empty space: its point and normal.
fn space_plane(u: &Ui3, through: DVec3) -> (DVec3, DVec3) {
    if let Some((_, f)) = &u.custom {
        return (f.origin, f.normal());
    }
    (through, [DVec3::Z, DVec3::X, DVec3::Y][u.plane as usize % 3])
}

/// Where a click would put a point, and how it got there.
pub struct Target {
    pub at: DVec3,
    /// One of the sketch's own points.
    pub point: Option<usize>,
    /// On the model (a vertex, an edge, a face, the origin): it is fixed there.
    pub model: bool,
    /// Along X, Y or Z from the last point.
    pub along: Option<u8>,
}

fn target(cad: &Cad, vi: &ViewInfo, cur: Vec2, hit: Option<Sel>) -> Option<Target> {
    let s = sketch(cad)?;
    let u = &cad.s3;
    let from = match u.tool {
        Tool3::Line | Tool3::Centerline => u.last.map(|p| s.p(p)),
        Tool3::Spline => u.spline.last().copied(),
        Tool3::Arc | Tool3::Circle | Tool3::Arc3 => u.arc.first().copied(),
        Tool3::TangentArc => u.last.map(|p| s.p(p)),
        _ => None,
    };
    let infer = matches!(u.tool, Tool3::Line | Tool3::Centerline | Tool3::Spline);
    // Its own points first.
    let used = s.used_points();
    if let Some(p) = (0..s.points.len()).filter(|i| used[*i] && !s.points[*i].deleted).map(|i| (i, vi.to_screen_d(s.p(i)).distance(cur))).filter(|x| x.1 < 9.0).min_by(|a, b| a.1.total_cmp(&b.1)) {
        return Some(Target { at: s.p(p.0), point: Some(p.0), model: false, along: None });
    }
    let (o, d) = vi.ray(cur);
    let (o, d) = (o.as_dvec3(), d.as_dvec3());
    let model = match hit {
        Some(Sel::Origin) => Some(DVec3::ZERO),
        Some(Sel::Feature(id)) => cad.out.points.get(&id).copied().or_else(|| cad.out.triads.get(&id).map(|f| f.origin)),
        Some(Sel::Edge(e)) => cad.out.edges.get(e).and_then(|e| crate::view::edge_spots(e).into_iter().map(|(_, p)| (p, vi.to_screen_d(p).distance(cur))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)),
        Some(Sel::Face(_)) => crate::view::pick_face(cad, vi, cur).map(|(_, t)| o + d * t as f64),
        _ => None,
    };
    if let Some(at) = model {
        return Some(Target { at, point: None, model: true, along: None });
    }
    let (q, n) = space_plane(u, from.unwrap_or(DVec3::ZERO));
    let den = d.dot(n);
    if den.abs() < 1e-9 {
        return None;
    }
    let at = o + d * ((q - o).dot(n) / den);
    let at = (at * 100.0).round() / 100.0;
    let Some(from) = from.filter(|_| infer) else {
        return Some(Target { at, point: None, model: false, along: None });
    };
    // Along an axis when the line nearly is (as SolidWorks infers it).
    let delta = at - from;
    let len = delta.length();
    if len > 1e-9 {
        for (k, axis) in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().enumerate() {
            let along = delta.dot(axis);
            if (delta - axis * along).length() < 0.08 * len {
                return Some(Target { at: from + axis * ((along * 100.0).round() / 100.0), point: None, model: false, along: Some(k as u8) });
            }
        }
    }
    Some(Target { at, point: None, model: false, along: None })
}

/// A change to the sketch, undoable; solved after. Kept only if it does not
/// over-define the sketch (unless it already was).
fn change(cad: &mut Cad, f: impl FnOnce(&mut Sketch3)) -> bool {
    let Some((u, s, dirty)) = parts(cad) else { return false };
    let before = s.clone();
    let was_over = u.report.state == State3::Over;
    f(s);
    s.prune();
    let r = s.solve(&[]);
    if r.state == State3::Over && !was_over {
        *s = before;
        u.report = s.report();
        u.note = "That would over-define the 3D sketch: it fights the relations or dimensions there are.".into();
        return false;
    }
    u.undo.push(before);
    u.redo.clear();
    u.report = r;
    u.note.clear();
    *dirty = true;
    true
}

fn line_ends(s: &Sketch3, e: usize) -> Option<(DVec3, DVec3)> {
    s.line(e).map(|(a, b)| (s.p(a), s.p(b)))
}

/// The middle of an entity, for marks beside it.
fn mid_of(s: &Sketch3, e: usize) -> Option<DVec3> {
    if let Some((a, b)) = line_ends(s, e) {
        return Some((a + b) * 0.5);
    }
    let c = s.curve(e);
    c.get(c.len() / 2).copied()
}

/// The normal of the space plane.
fn plane_normal(u: &Ui3) -> DVec3 {
    space_plane(u, DVec3::ZERO).1
}

/// The way an entity leaves its end `q`, on along it: for a tangent arc.
fn leaving(s: &Sketch3, q: usize) -> Option<(usize, DVec3)> {
    for (e, ent) in s.live_entities() {
        let t = match &ent.kind {
            E3Kind::Line { a, b } if *b == q => s.p(*b) - s.p(*a),
            E3Kind::Line { a, b } if *a == q => s.p(*a) - s.p(*b),
            E3Kind::Arc { a, b, .. } if *a == q || *b == q => {
                let Some(r) = s.round(e) else { continue };
                let along = r.n.cross(s.p(q) - r.c);
                if *b == q { along } else { -along }
            }
            E3Kind::Spline { pts } if pts.len() >= 2 && (pts[0] == q || pts[pts.len() - 1] == q) => {
                let c = s.curve(e);
                if pts[0] == q { c[0] - c[1] } else { c[c.len() - 1] - c[c.len() - 2] }
            }
            _ => continue,
        };
        if let Some(t) = t.try_normalize() {
            return Some((e, t));
        }
    }
    None
}

/// A tangent arc from `start` leaving along `t` to `end`: its center and
/// normal (counterclockwise from start to end).
fn tangent_arc(start: DVec3, t: DVec3, end: DVec3) -> Option<(DVec3, DVec3)> {
    let d = end - start;
    let side = d - t * d.dot(t);
    if side.length() < 1e-6 * d.length().max(1e-9) {
        return None;
    }
    let m = side.normalize();
    let r = d.length_squared() / (2.0 * d.dot(m));
    Some((start + m * r, t.cross(m).normalize()))
}

/// The world point on an entity nearest the mouse.
fn on_entity(s: &Sketch3, vi: &ViewInfo, e: usize, cur: Vec2) -> DVec3 {
    let c = s.curve(e);
    let mut best = (f32::MAX, c.first().copied().unwrap_or(DVec3::ZERO));
    for w in c.windows(2) {
        let (a, b) = (vi.to_screen_d(w[0]), vi.to_screen_d(w[1]));
        let ab = b - a;
        let t = ((cur - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let d = cur.distance(a + ab * t);
        if d < best.0 {
            best = (d, w[0].lerp(w[1], t as f64));
        }
    }
    best.1
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// What of the sketch is under the mouse.
fn pick(cad: &Cad, vi: &ViewInfo, cur: Vec2) -> Option<S3> {
    let s = sketch(cad)?;
    if let Some((r, _)) = cad.s3.labels.iter().find(|(_, r)| r.expand(2.0).contains(egui::pos2(cur.x, cur.y))) {
        return Some(S3::Relation(*r));
    }
    let used = s.used_points();
    let near_point = (0..s.points.len()).filter(|i| used[*i] && !s.points[*i].deleted).map(|i| (i, vi.to_screen_d(s.p(i)).distance(cur))).filter(|x| x.1 < 8.0).min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((p, _)) = near_point {
        return Some(S3::Point(p));
    }
    let mut best: Option<(usize, f32)> = None;
    for (e, ent) in s.live_entities() {
        if let E3Kind::Point { .. } = ent.kind {
            continue;
        }
        let pts = s.curve(e);
        let scr: Vec<Vec2> = pts.iter().map(|p| vi.to_screen_d(*p)).collect();
        let d = scr.windows(2).map(|w| seg_dist(cur, w[0], w[1])).fold(f32::MAX, f32::min);
        if d < 6.0 && best.is_none_or(|b| d < b.1) {
            best = Some((e, d));
        }
    }
    best.map(|b| S3::Entity(b.0))
}

fn double_click(u: &mut Ui3, cur: Vec2) -> bool {
    let now = bevy::platform::time::Instant::now();
    let double = u.last_click.is_some_and(|(t, p)| now.duration_since(t).as_secs_f64() < 0.4 && p.distance(cur) < 6.0);
    u.last_click = Some((now, cur));
    double
}

/// The mouse and keys while a 3D sketch is open. True when it used them.
pub fn input(cad: &mut Cad, vi: &ViewInfo, cur: Vec2, buttons: &ButtonInput<MouseButton>, keys: Option<&ButtonInput<KeyCode>>, hit: Option<Sel>) -> bool {
    if !active(cad) || sketch(cad).is_none() {
        return false;
    }
    let ctrl = keys.is_some_and(|k| k.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]));
    // Not while a field of the PropertyManager is typed in.
    if let Some(k) = keys {
        keys_input(cad, k);
    }
    if cad.s3.modify.is_some() {
        return true;
    }
    // A drag going on.
    if cad.s3.drag.is_some() {
        if !buttons.pressed(MouseButton::Left) {
            if cad.s3.drag.take().is_some_and(|d| d.moved) {
                if let Some(pm) = cad.pm.as_mut() {
                    pm.preview_dirty = true;
                }
            }
            return true;
        }
        drag_to(cad, vi, cur);
        return true;
    }
    let own = if vi.over_viewport { pick(cad, vi, cur) } else { None };
    cad.s3.hover = own;
    let pressed = buttons.just_pressed(MouseButton::Left) && vi.over_viewport;
    // Ctrl+click on a plane or flat face: points land on it (a 3D sketch plane).
    if pressed && ctrl && cad.s3.tool.draws() {
        let plane = match hit {
            Some(Sel::Plane(p)) => Some((p.name().to_string(), p.frame())),
            Some(Sel::Feature(id)) if cad.doc.get(id).is_some_and(|f| f.kind.is_plane()) => cad.out.frames.get(&id).map(|f| (cad.feature_name(id), *f)),
            Some(Sel::Face(f)) => cad.out.faces.get(f).filter(|f| f.planar).map(|f| ("Face".to_string(), f.frame())),
            _ => None,
        };
        if let Some(p) = plane {
            cad.s3.note = format!("Points now land on {}. Tab goes back to XY, YZ, ZX.", p.0);
            cad.s3.custom = Some(p);
            return true;
        }
    }
    // The way the mouse turns around a centerpoint arc's center.
    if cad.s3.tool == Tool3::Arc && cad.s3.arc.len() == 2 {
        if let Some(t) = target(cad, vi, cur, hit) {
            let u = &mut cad.s3;
            let (c, a, n) = (u.arc[0], u.arc[1], plane_normal(u));
            let x = (a - c).normalize_or_zero();
            let y = n.cross(x);
            let ang = (t.at - c).dot(y).atan2((t.at - c).dot(x));
            if let Some(prev) = u.turn_at {
                let mut d = ang - prev;
                if d > std::f64::consts::PI {
                    d -= std::f64::consts::TAU;
                } else if d < -std::f64::consts::PI {
                    d += std::f64::consts::TAU;
                }
                u.turn += d;
            }
            u.turn_at = Some(ang);
        }
    }
    match cad.s3.tool {
        Tool3::Select => select_input(cad, cur, pressed, ctrl, own),
        Tool3::Arc | Tool3::Arc3 | Tool3::Circle | Tool3::TangentArc => {
            if pressed {
                arc_click(cad, vi, cur, hit);
            }
            pressed
        }
        Tool3::Trim | Tool3::Extend => {
            if pressed {
                if let Some(S3::Entity(e)) = own {
                    let at = sketch(cad).map(|s| on_entity(s, vi, e, cur)).unwrap_or_default();
                    let trim = cad.s3.tool == Tool3::Trim;
                    let mut err = None;
                    change(cad, |s| {
                        if let Err(m) = if trim { s.trim(e, at) } else { s.extend(e, at) } {
                            err = Some(m);
                        }
                    });
                    if let Some(m) = err {
                        cad.s3.note = m;
                    }
                }
            }
            pressed
        }
        Tool3::Convert => {
            if pressed {
                let curves: Vec<Vec<DVec3>> = match hit {
                    Some(Sel::Edge(i)) => cad.out.edges.get(i).map(|e| vec![e.fine.clone()]).unwrap_or_default(),
                    Some(Sel::Face(f)) => cad.out.faces.get(f).map(|f| f.edges.iter().filter_map(|i| cad.out.edges.get(*i)).map(|e| e.fine.clone()).collect()).unwrap_or_default(),
                    _ => vec![],
                };
                if curves.is_empty() {
                    cad.s3.note = "Convert Entities: click model edges, or a face for all its edges.".into();
                } else {
                    let mut made = 0;
                    change(cad, |s| made = curves.iter().filter(|c| s.add_fixed_curve(c).is_some()).count());
                    cad.s3.note = if made == 0 { "Those edges are in the sketch already.".into() } else { format!("Convert Entities: {made} edge(s) added, fixed where they are.") };
                }
            }
            pressed
        }
        Tool3::Intersect => {
            if pressed {
                let plane = match hit {
                    Some(Sel::Plane(p)) => Some(p.frame()),
                    Some(Sel::Feature(id)) if cad.doc.get(id).is_some_and(|f| f.kind.is_plane()) => cad.out.frames.get(&id).copied(),
                    Some(Sel::Face(f)) => cad.out.faces.get(f).filter(|f| f.planar).map(|f| f.frame()),
                    _ => None,
                };
                match plane {
                    Some(f) => cad.s3.intersect = Some(f),
                    None => cad.s3.note = "Intersection Curve: click a plane or a flat face; the sketch gets the curves where it cuts the model.".into(),
                }
            }
            pressed
        }

        Tool3::Line | Tool3::Centerline => {
            if pressed {
                line_click(cad, vi, cur, hit);
            }
            pressed
        }
        Tool3::Spline => {
            if pressed {
                if double_click(&mut cad.s3, cur) {
                    finish_spline(cad);
                } else if let Some(t) = target(cad, vi, cur, hit) {
                    cad.s3.spline.push(t.at);
                }
            }
            pressed
        }
        Tool3::Point => {
            if pressed {
                if let Some(t) = target(cad, vi, cur, hit).filter(|t| t.point.is_none()) {
                    change(cad, |s| {
                        let p = s.add_point(t.at);
                        s.add_entity(E3Kind::Point { p }, false);
                        if t.model {
                            s.add_relation(Rel3::Fix(p, t.at));
                        }
                    });
                }
            }
            pressed
        }
        Tool3::Dim => {
            if pressed {
                dim_click(cad, cur, own);
            }
            pressed
        }
    }
}

fn keys_input(cad: &mut Cad, keys: &ButtonInput<KeyCode>) {
    if keys.just_pressed(KeyCode::Escape) {
        let u = &mut cad.s3;
        if u.modify.is_some() {
            close_modify(cad, false);
        } else if !u.spline.is_empty() {
            finish_spline(cad);
        } else if !u.arc.is_empty() {
            u.arc.clear();
            u.arc_ids.clear();
            u.turn = 0.0;
            u.turn_at = None;
        } else if u.last.is_some() {
            u.last = None;
        } else if !u.dim.is_empty() {
            u.dim.clear();
        } else {
            u.tool = Tool3::Select;
        }
    }
    if keys.just_pressed(KeyCode::Tab) {
        let u = &mut cad.s3;
        u.custom = None;
        u.plane = (u.plane + 1) % 3;
    }
    if keys.just_pressed(KeyCode::Delete) {
        delete_selected(cad);
    }
    if crate::shortcuts::hit(keys, crate::shortcuts::Do::Undo) {
        undo(cad, true);
    }
    if crate::shortcuts::hit(keys, crate::shortcuts::Do::Redo) {
        undo(cad, false);
    }
}

pub fn undo(cad: &mut Cad, back: bool) {
    let Some((u, s, dirty)) = parts(cad) else { return };
    let (from, to) = if back { (&mut u.undo, &mut u.redo) } else { (&mut u.redo, &mut u.undo) };
    if let Some(prev) = from.pop() {
        to.push(std::mem::replace(s, prev));
        u.report = s.report();
        u.sel.clear();
        u.last = None;
        *dirty = true;
    }
}

fn select_input(cad: &mut Cad, cur: Vec2, pressed: bool, ctrl: bool, own: Option<S3>) -> bool {
    if !pressed {
        return false;
    }
    let double = double_click(&mut cad.s3, cur);
    let Some(h) = own else {
        if !ctrl {
            cad.s3.sel.clear();
        }
        return false;
    };
    if double {
        if let S3::Relation(r) = h {
            open_modify(cad, r, cur, false);
            return true;
        }
    }
    let u = &mut cad.s3;
    if ctrl {
        match u.sel.iter().position(|x| *x == h) {
            Some(i) => {
                u.sel.remove(i);
            }
            None => u.sel.push(h),
        }
    } else if !u.sel.contains(&h) {
        u.sel = vec![h];
    }
    // Points and entities can be dragged.
    let Some(s) = sketch(cad) else { return true };
    let pts: Vec<usize> = match h {
        S3::Point(p) => vec![p],
        S3::Entity(e) => s.entity_points(e),
        S3::Relation(_) => vec![],
    };
    if !pts.is_empty() {
        let grab = pts.iter().map(|p| s.p(*p)).sum::<DVec3>() / pts.len() as f64;
        let d = Drag3 { pts: pts.iter().map(|p| (*p, s.p(*p))).collect(), grab, start: cur, moved: false };
        cad.s3.drag = Some(d);
    }
    true
}

/// The points dragged follow the mouse, on the plane through where they were
/// grabbed, square to the view; the relations come along.
fn drag_to(cad: &mut Cad, vi: &ViewInfo, cur: Vec2) {
    let Some(d) = cad.s3.drag.as_ref() else { return };
    if !d.moved && d.start.distance(cur) < 3.0 {
        return;
    }
    let (o, dir) = vi.ray(cur);
    let (o, dir) = (o.as_dvec3(), dir.as_dvec3());
    let n = dir;
    let den = dir.dot(n);
    if den.abs() < 1e-9 {
        return;
    }
    let at = o + dir * ((d.grab - o).dot(n) / den);
    let delta = at - d.grab;
    let first = !d.moved;
    let want: Vec<(usize, DVec3)> = d.pts.iter().map(|(p, was)| (*p, *was + delta)).collect();
    let Some((u, s, dirty)) = parts(cad) else { return };
    if first {
        u.undo.push(s.clone());
        u.redo.clear();
    }
    if let Some(d) = u.drag.as_mut() {
        d.moved = true;
    }
    u.report = s.solve(&want);
    // The model follows once the mouse is let go.
    let _ = dirty;
}

fn line_click(cad: &mut Cad, vi: &ViewInfo, cur: Vec2, hit: Option<Sel>) {
    let construction = cad.s3.tool == Tool3::Centerline;
    // A click on the last point again ends the chain (SolidWorks: double-click).
    let double = double_click(&mut cad.s3, cur);
    if let (Some(l), Some(s)) = (cad.s3.last, sketch(cad)) {
        if double || vi.to_screen_d(s.p(l)).distance(cur) < 7.0 {
            cad.s3.last = None;
            return;
        }
    }
    let Some(t) = target(cad, vi, cur, hit) else {
        cad.s3.note = "The view looks along the space plane: press Tab to change it (XY, YZ, ZX).".into();
        return;
    };
    let last = cad.s3.last;
    let mut made = None;
    let ok = change(cad, |s| {
        let p = match t.point {
            Some(p) => p,
            None => {
                let p = s.add_point(t.at);
                if t.model {
                    s.add_relation(Rel3::Fix(p, t.at));
                }
                p
            }
        };
        if let Some(l) = last.filter(|l| *l != p) {
            let e = s.add_line(l, p, construction);
            if let Some(k) = t.along {
                s.add_relation(Rel3::Along(e, k));
            }
        }
        made = Some(p);
    });
    if !ok {
        return;
    }
    // Onto one of its points: a chain ends where it meets the sketch again.
    cad.s3.last = if last.is_some() && t.point.is_some() { None } else { made };
}

fn finish_spline(cad: &mut Cad) {
    let pts = std::mem::take(&mut cad.s3.spline);
    if pts.len() < 2 {
        return;
    }
    change(cad, |s| {
        let ids: Vec<usize> = pts.iter().map(|p| s.add_point(*p)).collect();
        s.add_entity(E3Kind::Spline { pts: ids }, false);
    });
}

/// A point for an arc: one of the sketch's own where the mouse was on it, or
/// a new one (fixed on the model).
fn place(s: &mut Sketch3, at: DVec3, t: &Target) -> usize {
    match t.point.filter(|p| s.p(*p).distance(at) < 1e-9) {
        Some(p) => p,
        None => {
            let p = s.add_point(at);
            if t.model {
                s.add_relation(Rel3::Fix(p, at));
            }
            p
        }
    }
}

/// A click of the arc and circle tools.
fn arc_click(cad: &mut Cad, vi: &ViewInfo, cur: Vec2, hit: Option<Sel>) {
    let tool = cad.s3.tool;
    let Some(t) = target(cad, vi, cur, hit) else {
        cad.s3.note = "The view looks along the space plane: press Tab to change it (XY, YZ, ZX).".into();
        return;
    };
    if tool == Tool3::TangentArc {
        let Some(s) = sketch(cad) else { return };
        let Some(start) = cad.s3.last else {
            // First the end of a line or arc to go on from.
            match t.point.filter(|p| leaving(s, *p).is_some()) {
                Some(p) => cad.s3.last = Some(p),
                None => cad.s3.note = "Tangent Arc: click the end of a line or arc first.".into(),
            }
            return;
        };
        let Some((from, dir)) = leaving(s, start) else { return };
        let Some((c, n)) = tangent_arc(s.p(start), dir, t.at) else {
            cad.s3.note = "The arc would be straight: click off the line.".into();
            return;
        };
        let mut end = None;
        let ok = change(cad, |s| {
            let b = place(s, t.at, &t);
            let cp = s.add_point(c);
            let arc = s.add_entity(E3Kind::Arc { c: cp, a: start, b, n }, false);
            s.add_relation(Rel3::Tangent(from, arc));
            end = Some(b);
        });
        if ok {
            cad.s3.last = end;
        }
        return;
    }
    cad.s3.arc.push(t.at);
    cad.s3.arc_ids.push(t.point);
    let pts = cad.s3.arc.clone();
    let ids = cad.s3.arc_ids.clone();
    // A point clicked on one of the sketch's own is that one (the path goes
    // on through it).
    let own = |s: &mut Sketch3, k: usize, at: DVec3| ids[k].unwrap_or_else(|| s.add_point(at));
    let n = plane_normal(&cad.s3);
    let done = match (tool, &pts[..]) {
        (Tool3::Circle, [c, r]) => {
            let (c, r) = (*c, *r);
            if c.distance(r) > 1e-9 {
                change(cad, |s| {
                    let cp = own(s, 0, c);
                    let rp = place(s, r, &t);
                    s.add_entity(E3Kind::Circle { c: cp, r: rp, n }, false);
                });
            }
            true
        }
        (Tool3::Arc, [c, a, b]) => {
            let (c, a, b) = (*c, *a, *b);
            let rad = a.distance(c);
            let b = c + (b - c - n * (b - c).dot(n)).normalize_or_zero() * rad;
            let n = if cad.s3.turn >= 0.0 { n } else { -n };
            if rad > 1e-9 && a.distance(b) > 1e-9 {
                change(cad, |s| {
                    let cp = own(s, 0, c);
                    let ap = own(s, 1, a);
                    let bp = own(s, 2, b);
                    s.add_entity(E3Kind::Arc { c: cp, a: ap, b: bp, n }, false);
                });
            }
            true
        }
        (Tool3::Arc3, [a, b, m]) => {
            let (a, b, m) = (*a, *b, *m);
            match circumcenter(a, m, b) {
                Some((c, n)) => {
                    change(cad, |s| {
                        let cp = s.add_point(c);
                        let ap = own(s, 0, a);
                        let bp = own(s, 1, b);
                        s.add_entity(E3Kind::Arc { c: cp, a: ap, b: bp, n }, false);
                    });
                }
                None => cad.s3.note = "The three points are in a line: no arc goes through them.".into(),
            }
            true
        }
        _ => false,
    };
    if done {
        cad.s3.arc.clear();
        cad.s3.arc_ids.clear();
        cad.s3.turn = 0.0;
        cad.s3.turn_at = None;
    }
}

fn dim_click(cad: &mut Cad, cur: Vec2, own: Option<S3>) {
    let Some(s) = sketch(cad) else { return };
    let is_line = |e: usize| s.line(e).is_some() || s.round(e).is_some();
    match own {
        Some(S3::Relation(r)) => {
            open_modify(cad, r, cur, false);
            return;
        }
        Some(h @ S3::Point(_)) | Some(h @ S3::Entity(_)) => {
            if let S3::Entity(e) = h {
                if !is_line(e) {
                    cad.s3.note = "Smart Dimension in a 3D sketch: a line (its length), an arc or circle (its radius or diameter), two points, or two lines (their angle).".into();
                    return;
                }
            }
            cad.s3.dim.push(h);
        }
        None => {
            // A line picked, then empty space: its length.
            if let [S3::Entity(e)] = cad.s3.dim[..] {
                let r = size_dim(s, e);
                cad.s3.dim.clear();
                if let Some(r) = r {
                    add_dim(cad, r, cur);
                }
            }
            return;
        }
    }
    let s = sketch(cad).unwrap();
    let rel = match cad.s3.dim[..] {
        [S3::Point(a), S3::Point(b)] if a != b => Some(Rel3::Distance(a, b, round(s.p(a).distance(s.p(b))))),
        [S3::Entity(a), S3::Entity(b)] if a != b => {
            let (u, v) = (line_ends(s, a).map(|(p, q)| q - p), line_ends(s, b).map(|(p, q)| q - p));
            match (u, v) {
                (Some(u), Some(v)) => Some(Rel3::Angle(a, b, (u.normalize().dot(v.normalize()).clamp(-1.0, 1.0).acos().to_degrees() * 100.0).round() / 100.0)),
                _ => None,
            }
        }
        [S3::Entity(a), S3::Entity(b)] if a == b => size_dim(s, a),
        [_, _] => {
            cad.s3.dim.clear();
            None
        }
        _ => None,
    };
    if let Some(r) = rel {
        cad.s3.dim.clear();
        add_dim(cad, r, cur);
    }
}

/// The size of one entity: a line's length, an arc's radius, a circle's
/// diameter.
fn size_dim(s: &Sketch3, e: usize) -> Option<Rel3> {
    if let Some((a, b)) = line_ends(s, e) {
        return Some(Rel3::Length(e, round(a.distance(b))));
    }
    let r = s.round(e)?;
    Some(match s.entities[e].kind {
        E3Kind::Circle { .. } => Rel3::Diameter(e, round(2.0 * r.r)),
        _ => Rel3::Radius(e, round(r.r)),
    })
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn add_dim(cad: &mut Cad, r: Rel3, at: Vec2) {
    let mut idx = None;
    if change(cad, |s| idx = Some(s.add_relation(r))) {
        if let Some(i) = idx {
            open_modify(cad, i, at, true);
        }
    }
}

fn open_modify(cad: &mut Cad, rel: usize, at: Vec2, fresh: bool) {
    let Some(v) = sketch(cad).and_then(|s| s.relations.get(rel)).and_then(|r| r.kind.value()) else { return };
    cad.s3.modify = Some(Modify { rel, value: v, at, fresh });
}

fn close_modify(cad: &mut Cad, apply: bool) {
    let Some(m) = cad.s3.modify.take() else { return };
    if apply {
        let ok = change(cad, |s| {
            if let Some(r) = s.relations.get_mut(m.rel) {
                r.kind.set_value(m.value);
            }
        });
        if !ok {
            cad.s3.note = "That value cannot be met with the other relations: the sketch is left as it was.".into();
        }
    } else if m.fresh {
        // A new dimension cancelled goes away, with its undo step.
        if let Some((u, s, dirty)) = parts(cad) {
            if let Some(prev) = u.undo.pop() {
                *s = prev;
                u.report = s.report();
                *dirty = true;
            }
        }
    }
}

fn delete_selected(cad: &mut Cad) {
    let sel = std::mem::take(&mut cad.s3.sel);
    if sel.is_empty() {
        return;
    }
    change(cad, |s| {
        for x in &sel {
            match *x {
                S3::Entity(e) => s.delete_entity(e),
                S3::Relation(r) => s.relations[r].deleted = true,
                S3::Point(p) => {
                    let users: Vec<usize> = s.live_entities().filter(|(e, _)| s.entity_points(*e).contains(&p)).map(|(e, _)| e).collect();
                    for e in users {
                        s.delete_entity(e);
                    }
                    s.points[p].deleted = true;
                }
            }
        }
    });
}

// ---------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------

const INK_FREE: Color32 = Color32::from_rgb(20, 60, 200);
const INK_HELD: Color32 = Color32::from_rgb(20, 20, 20);
const INK_BAD: Color32 = Color32::from_rgb(210, 0, 0);
const INK_SEL: Color32 = Color32::from_rgb(40, 140, 255);
const INK_HOT: Color32 = Color32::from_rgb(255, 128, 0);

fn to(vi: &ViewInfo, p: DVec3) -> Pos2 {
    let q = vi.to_screen_d(p);
    egui::pos2(q.x, q.y)
}

fn dashed(painter: &egui::Painter, pts: &[Pos2], stroke: Stroke) {
    for w in pts.windows(2) {
        painter.extend(egui::Shape::dashed_line(&[w[0], w[1]], stroke, 6.0, 4.0));
    }
}

/// The sketch over the model: entities in their colors, points, relation
/// marks, dimensions, the space handle and the line to the mouse.
pub fn overlay(painter: &egui::Painter, cad: &mut Cad, vi: &ViewInfo) {
    let Some(s) = sketch(cad).cloned() else {
        cad.s3.labels.clear();
        return;
    };
    let u = &cad.s3;
    let bad_ents: Vec<usize> = u.report.bad.iter().filter_map(|r| s.relations.get(*r)).flat_map(|r| r.kind.entities()).collect();
    let defined = |p: usize| u.report.defined.get(p).copied().unwrap_or(false);
    let color_of = |x: S3, held: bool, bad: bool| {
        if u.sel.contains(&x) {
            INK_SEL
        } else if u.hover == Some(x) {
            INK_HOT
        } else if bad {
            INK_BAD
        } else if held {
            INK_HELD
        } else {
            INK_FREE
        }
    };
    // Trim and Extend: only the piece that goes or comes is lit.
    let shown = match (u.tool, u.hover, vi.cursor) {
        (t @ (Tool3::Trim | Tool3::Extend), Some(S3::Entity(e)), Some(cur)) => {
            let at = on_entity(&s, vi, e, cur);
            Some((e, s.effect(e, |k| if t == Tool3::Trim { k.trim(e, at) } else { k.extend(e, at) })))
        }
        _ => None,
    };
    for (e, ent) in s.live_entities() {
        let held = s.entity_points(e).iter().all(|p| defined(*p));
        if let Some((_, effect)) = shown.as_ref().filter(|x| x.0 == e) {
            let ink = if bad_ents.contains(&e) { INK_BAD } else if held { INK_HELD } else { INK_FREE };
            let [gone, kept, added] = effect.clone().unwrap_or_else(|| [vec![], vec![s.curve(e)], vec![]]);
            for (list, stroke) in [(kept, Stroke::new(1.8, ink)), (gone, Stroke::new(2.6, INK_BAD)), (added, Stroke::new(2.6, INK_HOT))] {
                for run in list {
                    painter.add(egui::Shape::line(run.into_iter().map(|p| to(vi, p)).collect(), stroke));
                }
            }
            continue;
        }
        let col = color_of(S3::Entity(e), held, bad_ents.contains(&e));
        let w = if u.sel.contains(&S3::Entity(e)) || u.hover == Some(S3::Entity(e)) { 2.6 } else { 1.8 };
        if let E3Kind::Point { .. } = ent.kind {
            continue;
        }
        let pts: Vec<Pos2> = s.curve(e).into_iter().map(|p| to(vi, p)).collect();
        if ent.construction {
            dashed(painter, &pts, Stroke::new(1.4, col));
        } else {
            painter.add(egui::Shape::line(pts, Stroke::new(w, col)));
        }
    }
    let used = s.used_points();
    for (i, p) in s.points.iter().enumerate() {
        if p.deleted || !used[i] {
            continue;
        }
        let col = color_of(S3::Point(i), defined(i), false);
        let r = if u.hover == Some(S3::Point(i)) || u.sel.contains(&S3::Point(i)) { 4.5 } else { 3.2 };
        painter.circle_filled(to(vi, p.pos), r, col);
    }
    // Relation marks beside what they hold, and dimensions.
    let mut labels = vec![];
    let mut placed: Vec<(usize, u32)> = vec![];
    for (ri, r) in s.live_relations() {
        let bad = u.report.bad.contains(&ri);
        let key = S3::Relation(ri);
        let hot = u.sel.contains(&key) || u.hover == Some(key);
        match &r.kind {
            Rel3::Length(e, v) => {
                let Some((a, b)) = line_ends(&s, *e) else { continue };
                let (pa, pb) = (to(vi, a), to(vi, b));
                let d = (pb - pa).normalized();
                let n = egui::vec2(-d.y, d.x);
                let at = pa + (pb - pa) * 0.5 + n * 16.0;
                labels.push((ri, dim_text(painter, at, &crate::units::len(*v), bad, hot)));
            }
            Rel3::Distance(a, b, v) => {
                let (pa, pb) = (to(vi, s.p(*a)), to(vi, s.p(*b)));
                dashed(painter, &[pa, pb], Stroke::new(1.0, Color32::from_rgb(90, 90, 90)));
                let at = pa + (pb - pa) * 0.5 + egui::vec2(0.0, -12.0);
                labels.push((ri, dim_text(painter, at, &crate::units::len(*v), bad, hot)));
            }
            Rel3::Angle(a, b, v) => {
                let (Some((a0, a1)), Some((b0, b1))) = (line_ends(&s, *a), line_ends(&s, *b)) else { continue };
                // At the corner they share, or between their middles.
                let corner = [a0, a1].into_iter().find(|p| p.distance(b0) < 1e-6 || p.distance(b1) < 1e-6).unwrap_or((a0 + a1 + b0 + b1) * 0.25);
                let at = to(vi, corner) + egui::vec2(18.0, -18.0);
                labels.push((ri, dim_text(painter, at, &format!("{v:.2}°"), bad, hot)));
            }
            Rel3::Radius(e, v) | Rel3::Diameter(e, v) => {
                let Some(rd) = s.round(*e) else { continue };
                let rim = rd.at(rd.sweep / 2.0);
                let (pc, pr) = (to(vi, rd.c), to(vi, rim));
                dashed(painter, &[pc, pr], Stroke::new(1.0, Color32::from_rgb(90, 90, 90)));
                let d = (pr - pc).normalized();
                let label = if matches!(&r.kind, Rel3::Diameter(..)) { format!("Ø{}", crate::units::len(*v)) } else { format!("R{}", crate::units::len(*v)) };
                labels.push((ri, dim_text(painter, pr + d * 22.0, &label, bad, hot)));
            }
            k => {
                // Beside the entity, or the point, it holds.
                let anchor = match k.entities().first() {
                    Some(e) => mid_of(&s, *e),
                    None => k.points().first().map(|p| s.p(*p)),
                };
                let Some(anchor) = anchor else { continue };
                let owner = k.entities().first().copied().unwrap_or_else(|| usize::MAX - k.points().first().copied().unwrap_or(0));
                let n = placed.iter().filter(|x| x.0 == owner).count() as f32;
                placed.push((owner, 0));
                let c = to(vi, anchor) + egui::vec2(12.0 + n * 18.0, 12.0);
                labels.push((ri, badge(painter, c, k.glyph(), bad, hot)));
            }
        }
    }
    cad.s3.labels = labels;
    let u = &cad.s3;
    // The space handle: the plane new points land on, at the last point.
    if !u.tool.draws() {
        return;
    }
    let from = match u.tool {
        Tool3::Spline => u.spline.last().copied(),
        Tool3::Arc | Tool3::Arc3 | Tool3::Circle => u.arc.first().copied(),
        _ => u.last.map(|p| s.p(p)),
    };
    let base = from.unwrap_or(DVec3::ZERO);
    let size = vi.scale as f64 * 34.0;
    let (pu, pv, name) = match &u.custom {
        Some((n, f)) => (f.x.normalize(), f.y.normalize(), n.clone()),
        None => match u.plane {
            1 => (DVec3::Y, DVec3::Z, "YZ".to_string()),
            2 => (DVec3::Z, DVec3::X, "ZX".to_string()),
            _ => (DVec3::X, DVec3::Y, "XY".to_string()),
        },
    };
    let corner = if u.custom.is_some() { base - (base - u.custom.as_ref().unwrap().1.origin).dot(pu.cross(pv)) * pu.cross(pv) } else { base };
    let quad = [corner, corner + pu * size, corner + (pu + pv) * size, corner + pv * size].map(|p| to(vi, p));
    painter.add(egui::Shape::convex_polygon(quad.to_vec(), Color32::from_rgba_unmultiplied(70, 130, 220, 40), Stroke::new(1.0, Color32::from_rgb(70, 130, 220))));
    let axis_color = |k: usize| [Color32::from_rgb(220, 40, 40), Color32::from_rgb(30, 160, 60), Color32::from_rgb(40, 80, 230)][k];
    for (k, a) in [DVec3::X, DVec3::Y, DVec3::Z].into_iter().enumerate() {
        painter.line_segment([to(vi, base), to(vi, base + a * size * 1.3)], Stroke::new(1.4, axis_color(k)));
    }
    painter.text(to(vi, corner + (pu + pv) * size) + egui::vec2(4.0, -4.0), Align2::LEFT_BOTTOM, format!("{name}  (Tab)"), FontId::proportional(11.0), Color32::from_rgb(40, 70, 130));
    // The spline so far.
    if !u.spline.is_empty() {
        let curve: Vec<Pos2> = spline_curve(&u.spline).into_iter().map(|p| to(vi, p)).collect();
        painter.add(egui::Shape::line(curve, Stroke::new(1.8, INK_FREE)));
        for p in &u.spline {
            painter.circle_filled(to(vi, *p), 3.0, INK_FREE);
        }
    }
    // The line to the mouse.
    let Some(cur) = vi.cursor.filter(|_| vi.over_viewport) else { return };
    let Some(t) = target(cad, vi, cur, cad.hover) else { return };
    if matches!(u.tool, Tool3::Arc | Tool3::Arc3 | Tool3::Circle | Tool3::TangentArc) {
        arc_preview(painter, &s, u, vi, t.at);
        let end = to(vi, t.at);
        if t.point.is_some() || t.model {
            painter.circle_stroke(end, 6.0, Stroke::new(1.6, INK_HOT));
        }
        painter.circle_filled(end, 3.0, INK_HOT);
        return;
    }
    let end = to(vi, t.at);
    if t.point.is_some() || t.model {
        painter.circle_stroke(end, 6.0, Stroke::new(1.6, INK_HOT));
    }
    let Some(from) = from else {
        painter.circle_filled(end, 3.0, INK_HOT);
        return;
    };
    let color = t.along.map_or(INK_HOT, |k| axis_color(k as usize));
    let line = [to(vi, from), end];
    if cad.s3.tool == Tool3::Centerline {
        dashed(painter, &line, Stroke::new(2.0, color));
    } else {
        painter.line_segment(line, Stroke::new(2.0, color));
    }
    painter.circle_filled(end, 3.0, color);
    let d = t.at - from;
    let label = match t.along {
        Some(k) => format!("Along {}   {}", ["X", "Y", "Z"][k as usize], crate::units::len(d.length())),
        None => format!("{}   dX {:.2}  dY {:.2}  dZ {:.2}", crate::units::len(d.length()), d.x, d.y, d.z),
    };
    painter.text(end + egui::vec2(12.0, 10.0), Align2::LEFT_TOP, label, FontId::proportional(12.0), color);
}

/// The arc or circle being drawn, to the mouse.
fn arc_preview(painter: &egui::Painter, s: &Sketch3, u: &Ui3, vi: &ViewInfo, at: DVec3) {
    let ink = Stroke::new(1.8, INK_HOT);
    let n = plane_normal(u);
    let draw_arc = |c: DVec3, a: DVec3, n: DVec3, sweep: f64| {
        let r = a.distance(c);
        let x = (a - c).normalize_or_zero();
        let y = n.cross(x);
        let k = ((sweep.abs() / std::f64::consts::TAU) * 96.0).ceil().max(8.0) as usize;
        let pts: Vec<Pos2> = (0..=k).map(|i| sweep * i as f64 / k as f64).map(|t| to(vi, c + (x * t.cos() + y * t.sin()) * r)).collect();
        painter.add(egui::Shape::line(pts, ink));
    };
    let around = |c: DVec3, a: DVec3, b: DVec3, n: DVec3| {
        let x = (a - c).normalize_or_zero();
        let y = n.cross(x);
        (b - c).dot(y).atan2((b - c).dot(x)).rem_euclid(std::f64::consts::TAU)
    };
    match (u.tool, &u.arc[..]) {
        (Tool3::Circle, [c]) => draw_arc(*c, *c + (at - *c - n * (at - *c).dot(n)), n, std::f64::consts::TAU),
        (Tool3::Arc, [c]) => {
            painter.line_segment([to(vi, *c), to(vi, at)], Stroke::new(1.0, INK_HOT));
        }
        (Tool3::Arc, [c, a]) => {
            let n = if u.turn >= 0.0 { n } else { -n };
            draw_arc(*c, *a, n, around(*c, *a, at, n));
            painter.line_segment([to(vi, *c), to(vi, *a)], Stroke::new(1.0, INK_HOT));
        }
        (Tool3::Arc3, [a]) => {
            painter.line_segment([to(vi, *a), to(vi, at)], Stroke::new(1.0, INK_HOT));
        }
        (Tool3::Arc3, [a, b]) => {
            if let Some((c, n)) = circumcenter(*a, at, *b) {
                draw_arc(c, *a, n, around(c, *a, *b, n));
            }
        }
        (Tool3::TangentArc, _) => {
            if let Some((start, (_, dir))) = u.last.and_then(|p| leaving(s, p).map(|l| (s.p(p), l))) {
                if let Some((c, n)) = tangent_arc(start, dir, at) {
                    draw_arc(c, start, n, around(c, start, at, n));
                }
            }
        }
        _ => {}
    }
}

fn dim_text(painter: &egui::Painter, at: Pos2, text: &str, bad: bool, hot: bool) -> egui::Rect {
    let ink = if bad { INK_BAD } else if hot { INK_SEL } else { Color32::from_rgb(10, 10, 10) };
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(13.0), ink);
    let r = egui::Rect::from_center_size(at, galley.size() + egui::vec2(8.0, 4.0));
    painter.rect_filled(r, 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 210));
    painter.rect_stroke(r, 2.0, Stroke::new(1.0, if hot { INK_SEL } else { Color32::from_rgb(150, 150, 150) }), egui::StrokeKind::Inside);
    painter.galley(r.center() - galley.size() * 0.5, galley, ink);
    r
}

fn badge(painter: &egui::Painter, c: Pos2, glyph: &str, bad: bool, hot: bool) -> egui::Rect {
    let (fill, ink) = if bad { (Color32::from_rgb(255, 222, 222), INK_BAD) } else { (Color32::from_rgb(216, 242, 216), Color32::from_rgb(30, 120, 30)) };
    let w = if glyph.chars().count() > 1 { 22.0 } else { 16.0 };
    let r = egui::Rect::from_center_size(c, egui::vec2(w, 16.0));
    painter.rect(r, 2.0, fill, Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { INK_SEL } else { ink }), egui::StrokeKind::Inside);
    painter.text(c, Align2::CENTER_CENTER, glyph, FontId::proportional(11.0), ink);
    r
}

/// The box that changes a dimension, where it was clicked.
pub fn modify_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(rel) = cad.s3.modify.as_ref().map(|m| m.rel) else { return };
    let angle = sketch(cad).and_then(|s| s.relations.get(rel)).is_some_and(|r| matches!(r.kind, Rel3::Angle(..)));
    let Some(m) = cad.s3.modify.as_mut() else { return };
    let (mut ok, mut cancel) = (false, false);
    egui::Window::new("Modify").id(egui::Id::new("sketch3d_modify")).fixed_pos(egui::pos2(m.at.x + 14.0, m.at.y + 14.0)).collapsible(false).resizable(false).title_bar(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let r = if angle {
                ui.add(egui::DragValue::new(&mut m.value).speed(0.5).range(0.0..=180.0).max_decimals(3).suffix("°"))
            } else {
                ui.add(egui::DragValue::new(&mut m.value).speed(0.5).range(0.0..=1e7).max_decimals(3).suffix(" mm"))
            };
            r.request_focus();
            if crate::icons::icon_button(ui, crate::icons::Icon::Check, 18.0, None, false, true, "OK (Enter)").clicked() {
                ok = true;
            }
            if crate::icons::icon_button(ui, crate::icons::Icon::Cross, 18.0, None, false, true, "Cancel (Esc)").clicked() {
                cancel = true;
            }
        });
    });
    ok |= ctx.input(|i| i.key_pressed(egui::Key::Enter));
    if ok {
        close_modify(cad, true);
    } else if cancel {
        close_modify(cad, false);
    }
}

// ---------------------------------------------------------------------
// PropertyManager
// ---------------------------------------------------------------------

/// What can be added to the things selected.
fn relations_for(s: &Sketch3, sel: &[S3]) -> Vec<(&'static str, Vec<Rel3>)> {
    let lines: Vec<usize> = sel.iter().filter_map(|x| if let S3::Entity(e) = x { s.line(*e).map(|_| *e) } else { None }).collect();
    let rounds: Vec<usize> = sel.iter().filter_map(|x| if let S3::Entity(e) = x { s.round(*e).map(|_| *e) } else { None }).collect();
    let splines: Vec<usize> = sel.iter().filter_map(|x| if let S3::Entity(e) = x { matches!(s.entities[*e].kind, E3Kind::Spline { .. }).then_some(*e) } else { None }).collect();
    let points: Vec<usize> = sel.iter().filter_map(|x| if let S3::Point(p) = x { Some(*p) } else { None }).collect();
    let others = sel.len() - lines.len() - points.len() - rounds.len() - splines.len();
    let mut out: Vec<(&'static str, Vec<Rel3>)> = vec![];
    if others > 0 {
        return out;
    }
    // Arcs, circles and spline ends.
    if !rounds.is_empty() || !splines.is_empty() {
        let curves: Vec<usize> = rounds.iter().chain(&splines).copied().collect();
        if points.is_empty() && lines.len() + curves.len() == 2 && splines.len() < 2 {
            let pair: Vec<usize> = lines.iter().chain(&curves).copied().collect();
            out.push(("Tangent", vec![Rel3::Tangent(pair[0], pair[1])]));
        }
        if lines.is_empty() && splines.is_empty() && points.is_empty() && rounds.len() >= 2 {
            let f = rounds[0];
            out.push(("Concentric", rounds[1..].iter().map(|r| Rel3::Concentric(f, *r)).collect()));
            out.push(("Equal", rounds[1..].iter().map(|r| Rel3::Equal(f, *r)).collect()));
        }
        if points.len() == 1 && rounds.len() == 1 && lines.is_empty() && splines.is_empty() {
            out.push(("Coincident", vec![Rel3::OnLine(points[0], rounds[0])]));
        }
        return out;
    }
    if !lines.is_empty() && points.is_empty() {
        for (k, name) in ["Along X", "Along Y", "Along Z"].into_iter().enumerate() {
            out.push((name, lines.iter().map(|l| Rel3::Along(*l, k as u8)).collect()));
        }
        for (k, name) in ["ParallelYZ", "ParallelZX", "ParallelXY"].into_iter().enumerate() {
            out.push((name, lines.iter().map(|l| Rel3::ParallelPlane(*l, k as u8)).collect()));
        }
        if lines.len() >= 2 {
            let f = lines[0];
            out.push(("Parallel", lines[1..].iter().map(|l| Rel3::Parallel(f, *l)).collect()));
            out.push(("Equal", lines[1..].iter().map(|l| Rel3::Equal(f, *l)).collect()));
            out.push(("Collinear", lines[1..].iter().map(|l| Rel3::Collinear(f, *l)).collect()));
        }
        if lines.len() == 2 {
            out.push(("Perpendicular", vec![Rel3::Perpendicular(lines[0], lines[1])]));
        }
    }
    if points.len() == 2 && lines.is_empty() {
        out.push(("Coincident", vec![Rel3::Coincident(points[0], points[1])]));
    }
    if points.len() == 1 && lines.len() == 1 {
        out.push(("Coincident", vec![Rel3::OnLine(points[0], lines[0])]));
        out.push(("Midpoint", vec![Rel3::Midpoint(points[0], lines[0])]));
    }
    if !points.is_empty() && lines.is_empty() {
        out.push(("Fix", points.iter().map(|p| Rel3::Fix(*p, s.p(*p))).collect()));
    }
    out
}

fn name_of(s: &Sketch3, x: S3) -> String {
    match x {
        S3::Point(p) => format!("Point{}", p + 1),
        S3::Entity(e) => match s.entities[e].kind {
            E3Kind::Line { .. } if s.entities[e].construction => format!("Centerline{}", e + 1),
            E3Kind::Line { .. } => format!("Line{}", e + 1),
            E3Kind::Spline { .. } => format!("Spline{}", e + 1),
            E3Kind::Point { .. } => format!("Point{}", e + 1),
            E3Kind::Arc { .. } => format!("Arc{}", e + 1),
            E3Kind::Circle { .. } => format!("Circle{}", e + 1),
        },
        S3::Relation(r) => s.relations.get(r).map_or("?".into(), |r| r.kind.name().to_string()),
    }
}

/// The 3D sketch's PropertyManager: tools, the space plane, how well it is
/// held, what is selected, its relations, and the bend radius of the path.
pub fn panel(ui: &mut egui::Ui, u: &mut Ui3, e: &mut Extra) {
    use crate::ui::{group_opt, mm_field};
    let Extra::Sketch3d { sketch: Some(s), radius, .. } = e else {
        ui.label("Opening the 3D sketch…");
        return;
    };
    let s: &mut Sketch3 = s;
    group_opt(ui, "Tools", |ui| {
        ui.horizontal_wrapped(|ui| {
            use crate::icons::Icon;
            for (t, tip) in [
                (Tool3::Select, "Select, and drag points and lines"),
                (Tool3::Line, "Line (L): click points; double-click or Esc ends the chain"),
                (Tool3::Centerline, "Centerline: held by relations, not part of the path"),
                (Tool3::Arc, "Centerpoint Arc: the center, the start, then the end"),
                (Tool3::TangentArc, "Tangent Arc: the end of a line or arc, then the end of the arc"),
                (Tool3::Arc3, "3 Point Arc: the start, the end, then a point on it"),
                (Tool3::Circle, "Circle: the center, then the radius"),
                (Tool3::Spline, "Spline: click its points; double-click or Esc ends it"),
                (Tool3::Point, "Point"),
                (Tool3::Dim, "Smart Dimension: a line, an arc or circle, two points, or two lines"),
                (Tool3::Trim, "Trim Entities: click the piece to cut off up to what crosses it"),
                (Tool3::Extend, "Extend Entities: click a line or arc near the end to run on"),
                (Tool3::Convert, "Convert Entities: model edges (or a face's edges), fixed where they are"),
                (Tool3::Intersect, "Intersection Curve: a plane or flat face; curves where it cuts the model"),
            ] {
                if crate::icons::icon_button(ui, t.icon().unwrap_or(Icon::Move), 26.0, None, u.tool == t, true, tip).clicked() {
                    u.tool = t;
                    u.last = None;
                    u.dim.clear();
                    u.arc.clear();
                    u.arc_ids.clear();
                }
            }
        });
    });
    group_opt(ui, "Space Plane", |ui| {
        ui.horizontal(|ui| {
            for (k, n) in ["XY", "YZ", "ZX"].into_iter().enumerate() {
                if ui.selectable_label(u.custom.is_none() && u.plane == k as u8, n).clicked() {
                    u.plane = k as u8;
                    u.custom = None;
                }
            }
            if let Some((n, _)) = &u.custom {
                ui.label(egui::RichText::new(format!("On {n}")).strong());
            }
        });
        ui.label(egui::RichText::new("Tab changes it. Ctrl+click a plane or flat face to draw on it. Points on the model stay there (Fix).").weak());
    });
    // How well it is held.
    let (text, col) = match u.report.state {
        State3::Full => ("Fully Defined", Color32::from_rgb(20, 20, 20)),
        State3::Over => ("Over Defined", INK_BAD),
        State3::Under => ("Under Defined", INK_FREE),
    };
    ui.label(egui::RichText::new(text).color(col).strong());
    if !u.note.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(&u.note).color(Color32::from_rgb(200, 90, 0))).wrap());
    }
    let mut changed: Option<Sketch3> = None;
    if !u.sel.is_empty() {
        group_opt(ui, "Selected Entities", |ui| {
            for x in u.sel.clone() {
                ui.label(name_of(s, x));
            }
        });
        // A point's place, to type.
        if let [S3::Point(p)] = u.sel[..] {
            group_opt(ui, "Point", |ui| {
                let mut at = s.p(p);
                let mut moved = false;
                for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                    let mut v = at[k];
                    if mm_field(ui, axis, &mut v, f64::MIN) {
                        at[k] = v;
                        moved = true;
                    }
                }
                if moved {
                    changed = Some(s.clone());
                    u.report = s.solve(&[(p, at)]);
                }
            });
        }
        if let [S3::Entity(e)] = u.sel[..] {
            if let Some((a, b)) = s.line(e).map(|(a, b)| (s.p(a), s.p(b))) {
                group_opt(ui, "Line", |ui| {
                    ui.label(format!("Length  {}", crate::units::len(a.distance(b))));
                    let d = b - a;
                    ui.label(egui::RichText::new(format!("dX {:.3}   dY {:.3}   dZ {:.3}", d.x, d.y, d.z)).weak());
                    let mut c = s.entities[e].construction;
                    if ui.checkbox(&mut c, "For construction").changed() {
                        changed = Some(s.clone());
                        s.entities[e].construction = c;
                    }
                });
            }
        }
        if let [S3::Entity(e)] = u.sel[..] {
            if let Some(r) = s.round(e) {
                group_opt(ui, "Arc", |ui| {
                    ui.label(format!("Radius  {}", crate::units::len(r.r)));
                    ui.label(egui::RichText::new(format!("Center  {:.3}, {:.3}, {:.3}", r.c.x, r.c.y, r.c.z)).weak());
                    let mut c = s.entities[e].construction;
                    if ui.checkbox(&mut c, "For construction").changed() {
                        changed = Some(s.clone());
                        s.entities[e].construction = c;
                    }
                });
            }
        }
        // Relations on what is selected.
        let mine: Vec<usize> = s
            .live_relations()
            .filter(|(ri, r)| {
                u.sel.iter().any(|x| match x {
                    S3::Entity(e) => r.kind.entities().contains(e) || s.entity_points(*e).iter().any(|p| r.kind.points().contains(p)),
                    S3::Point(p) => r.kind.points().contains(p),
                    S3::Relation(x) => x == ri,
                })
            })
            .map(|(ri, _)| ri)
            .collect();
        group_opt(ui, "Existing Relations", |ui| {
            if mine.is_empty() {
                ui.label(egui::RichText::new("None").weak());
            }
            let mut del = None;
            for ri in &mine {
                let r = &s.relations[*ri].kind;
                let label = match r.value() {
                    Some(v) if matches!(r, Rel3::Angle(..)) => format!("{}  {v:.2}°", r.name()),
                    Some(v) => format!("{}  {}", r.name(), crate::units::len(v)),
                    None => r.name().to_string(),
                };
                ui.horizontal(|ui| {
                    let bad = u.report.bad.contains(ri);
                    ui.label(egui::RichText::new(label).color(if bad { INK_BAD } else { ui.visuals().text_color() }));
                    if ui.small_button("×").on_hover_text("Delete the relation").clicked() {
                        del = Some(*ri);
                    }
                });
            }
            if let Some(ri) = del {
                changed = Some(s.clone());
                s.relations[ri].deleted = true;
                u.sel.retain(|x| *x != S3::Relation(ri));
            }
        });
        let add = relations_for(s, &u.sel);
        if !add.is_empty() {
            group_opt(ui, "Add Relations", |ui| {
                for (name, rs) in add {
                    if ui.button(name).clicked() {
                        let before = s.clone();
                        let was_over = u.report.state == State3::Over;
                        for r in rs {
                            s.add_relation(r);
                        }
                        let rep = s.solve(&[]);
                        if rep.state == State3::Over && !was_over {
                            *s = before;
                            u.report = s.report();
                            u.note = format!("{name} would over-define the 3D sketch: it fights the relations or dimensions there are.");
                        } else {
                            u.undo.push(before);
                            u.redo.clear();
                            u.report = rep;
                            u.note.clear();
                        }
                    }
                }
            });
        }
    }
    group_opt(ui, "Path", |ui| {
        mm_field(ui, "Bend Radius", radius, 0.0);
        ui.label(egui::RichText::new("Rounds the corners where two lines meet, for pipes and sweeps. Arcs and splines are part of the path too.").weak());
    });
    if let Some(before) = changed {
        u.undo.push(before);
        u.redo.clear();
        s.prune();
        u.report = s.solve(&[]);
    }
}

/// Intersection Curve, where the kernel is at hand: the curves where the
/// plane asked for cuts the model, as fixed sketch geometry.
pub fn intersect_pending(cad: &mut Cad, kernel: &mendy_kernel::Kernel) {
    let Some(frame) = cad.s3.intersect.take() else { return };
    let curves = match kernel.plane_curves(&frame) {
        Ok(c) => c,
        Err(e) => {
            cad.s3.note = e;
            return;
        }
    };
    let mut made = 0;
    change(cad, |s| made = curves.iter().filter(|c| s.add_fixed_curve(c).is_some()).count());
    cad.s3.note = if made == 0 { "The plane cuts nothing new of the model.".into() } else { format!("Intersection Curve: {made} curve(s) where the plane cuts the model, fixed there.") };
}
