//! Points picked in the window for a plugin (an input of kind "points"):
//! the middle of a round edge, the end or a point of an edge, a point on a
//! face, or a place in the open. With `"path": true` they are joined by
//! lines, and a place in the open is square to the last point: along X, Y
//! or Z from it, whichever the pointer is nearest to.

use bevy::math::DVec3;
use bevy::prelude::*;
use mendy_document::plugin::Port;
use serde_json::{Value, json};

use crate::state::{Cad, Sel};
use crate::view::ViewInfo;

/// A point, what it is on, and which way that faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub at: DVec3,
    /// "center" of a round edge, "vertex", "edge", "face" or "free".
    pub kind: &'static str,
    /// Out of the face it is on, or that the round edge bounds.
    pub direction: Option<DVec3>,
    pub radius: Option<f64>,
    /// The component it is on.
    pub comp: Option<u32>,
    /// The port of it, when it is on one.
    pub port: Option<Port>,
    /// The line through the middle of the cylinder it is on.
    pub axis: Option<(DVec3, DVec3)>,
    /// The library item it stands for: its id and its inputs.
    pub item: Option<Value>,
}

impl Spot {
    pub fn free(at: DVec3) -> Spot {
        Spot { at, kind: "free", direction: None, radius: None, comp: None, port: None, axis: None, item: None }
    }

    /// One a feature kept, where it is now.
    pub fn kept(cad: &Cad, v: &Value) -> Option<Spot> {
        let at = super::edit::place(cad, v)?;
        let kind = ["port", "center", "vertex", "edge", "face"].into_iter().find(|k| v["kind"] == *k).unwrap_or("free");
        let list = |v: &Value| v.as_array().filter(|a| a.len() == 3).map(|a| DVec3::new(a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0)));
        let comp = v["on"]["id"].as_u64().map(|i| i as u32).filter(|i| cad.asm.as_ref().is_some_and(|a| cad.in_assembly() && a.a.comp(*i).is_some()));
        let turned = super::edit::facing(cad, v);
        let port = comp.and_then(|i| Some((cad.asm.as_ref()?, i))).and_then(|(a, i)| super::edit::ports(&a.a, a.a.comp(i)?).into_iter().find(|p| v["on"]["port"] == p.name.as_str()));
        let pose = comp.and_then(|i| cad.asm.as_ref()?.a.comp(i)).map(|c| c.pose);
        let axis = pose.zip(list(&v["on"]["axis"]["point"])).zip(list(&v["on"]["axis"]["direction"])).map(|((q, p), d)| (q.point(p), q.q * d));
        Some(Spot { at, kind, direction: turned.or_else(|| list(&v["direction"])), radius: v["radius"].as_f64(), comp, port, axis, item: Some(v["item"].clone()).filter(Value::is_object) })
    }

    /// As a plugin is sent it.
    pub fn value(&self, cad: &Cad) -> Value {
        let mut v = json!({"kind": self.kind, "point": xyz(self.at)});
        if let Some(d) = self.direction {
            v["direction"] = xyz(d);
        }
        if let Some(r) = self.radius {
            v["radius"] = json!((r * 1e4).round() / 1e4);
        }
        if let Some((p, d)) = self.axis {
            v["axis"] = json!({"point": xyz(p), "direction": xyz(d)});
        }
        if let Some(i) = &self.item {
            v["item"] = i.clone();
        }
        // Where it is on its component, which holds when that is moved.
        if let Some((c, name)) = self.comp.and_then(|id| cad.asm.as_ref().and_then(|a| a.a.comp(id).map(|c| (c.clone(), a.a.comp_name(id))))) {
            v["component"] = name.into();
            v["on"] = json!({"id": c.id, "point": xyz(c.pose.back(self.at))});
            if let Some(p) = &self.port {
                v["on"]["port"] = p.name.clone().into();
                v["port"] = json!({"name": p.name, "size": p.size, "kind": p.kind, "depth": p.depth});
            }
            if let Some(d) = self.direction {
                v["on"]["direction"] = xyz(c.pose.q.conjugate() * d);
            }
            if let Some((p, d)) = self.axis {
                v["on"]["axis"] = json!({"point": xyz(c.pose.back(p)), "direction": xyz(c.pose.q.conjugate() * d)});
            }
            // The plugin feature that made it, and as what.
            if let Some((t, f)) = c.tag.as_ref().and_then(|t| Some((t, t.feature?))) {
                v["on"]["feature"] = f.into();
                v["on"]["tag"] = t.tag.clone().into();
            }
        }
        v
    }
}

pub(crate) fn xyz(p: DVec3) -> Value {
    // No "-0.0".
    let r = |x: f64| (x * 1e6).round() / 1e6 + 0.0;
    json!([r(p.x), r(p.y), r(p.z)])
}

/// Points being picked: the window's clicks go here, not to the selection.
#[derive(Clone, Debug, Default)]
pub struct Picking {
    /// The input they are for.
    pub owner: String,
    pub spots: Vec<Spot>,
    pub hot: Option<Spot>,
    pub path: bool,
    pub max: Option<usize>,
    /// One of the points under the button, and where that went down.
    held: Option<(usize, Vec2)>,
    /// What is dragged would go here, along a pipe: where, which way, and
    /// the radius of the pipe.
    pub sleeve: Option<(DVec3, DVec3, f64)>,
    /// Frames since the box they are for was drawn: gone, it stops.
    idle: u8,
}

impl Picking {
    pub fn new(owner: &str, spots: Vec<Spot>, path: bool, max: Option<usize>) -> Picking {
        Picking { owner: owner.into(), spots, hot: None, path, max, held: None, sleeve: None, idle: 0 }
    }

    /// Is one of them under the button?
    pub fn dragged(&self) -> bool {
        self.held.is_some()
    }

    pub fn alive(&mut self) {
        self.idle = 0;
    }
}

/// Stops when the box the points are for is no longer there.
pub fn tick(cad: &mut Cad) {
    if cad.points.is_none() {
        return;
    }
    let gone = cad.points.as_mut().is_some_and(|p| {
        p.idle = p.idle.saturating_add(1);
        p.idle > 4
    });
    if gone {
        cad.points = None;
    }
}

/// The component of a face or an edge.
fn comp_of(cad: &Cad, s: &Sel) -> Option<u32> {
    cad.asm.as_ref().filter(|_| cad.in_assembly()).and_then(|a| a.comp_of(s))
}

/// The middle of a round edge, with the way out of the flat face it bounds.
fn center(cad: &Cad, e: usize) -> Option<Spot> {
    let edge = cad.out.edges.get(e)?;
    let (at, radius) = crate::evaluate::circle(edge)?;
    // Whole circles, and the halves some of them are made of.
    let r = edge.edge_ref();
    if r.a.distance(r.b) > 1e-6 && (r.a.distance(at) + r.b.distance(at) - r.a.distance(r.b)).abs() > 1e-3 * radius {
        return None;
    }
    let flat = cad.out.faces.iter().filter(|f| f.planar && f.edges.contains(&e)).map(|f| f.normal).next();
    let direction = flat.or_else(|| {
        let p = &edge.fine;
        let u = *p.first()? - at;
        p.iter().map(|q| u.cross(*q - at)).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?.try_normalize()
    });
    Some(Spot { at, kind: "center", direction, radius: Some(radius), comp: comp_of(cad, &Sel::Edge(e)), port: None, axis: None, item: None })
}

/// What a point given by its coordinates is on: for the AI, which picks by them.
pub fn known(cad: &Cad, p: DVec3) -> Spot {
    let near = |q: DVec3| q.distance(p) < 1e-3;
    if let Some(s) = ports(cad).into_iter().find(|s| near(s.at)) {
        return s;
    }
    // (Where the middle is first: which way it faces is looked for among all
    // the faces there are.)
    // Not what the feature made itself: that is made anew.
    let mine = |s: &Sel| comp_of(cad, s).is_some_and(|c| super::feature::makes(cad, c));
    let round = |e: &usize| crate::evaluate::circle(&cad.out.edges[*e]).is_some_and(|(at, _)| near(at));
    if let Some(s) = (0..cad.out.edges.len()).filter(round).filter(|e| !mine(&Sel::Edge(*e))).find_map(|e| center(cad, e)) {
        return s;
    }
    for (i, e) in cad.out.edges.iter().enumerate() {
        let r = e.edge_ref();
        if r.a.distance(r.b) > 1e-6 && (near(r.a) || near(r.b)) && !mine(&Sel::Edge(i)) {
            return Spot { at: p, kind: "vertex", direction: None, radius: None, comp: comp_of(cad, &Sel::Edge(i)), port: None, axis: None, item: None };
        }
    }
    let far = super::mcp::face_distances(cad, p);
    let best = far.iter().enumerate().filter(|x| *x.1 < 1e-2 && !mine(&Sel::Face(x.0))).min_by(|a, b| a.1.total_cmp(b.1)).map(|x| x.0);
    match best {
        Some(f) => on_face(cad, f, p),
        None => Spot::free(p),
    }
}

pub(super) fn on_face(cad: &Cad, f: usize, at: DVec3) -> Spot {
    let face = cad.out.faces.get(f);
    let direction = face.filter(|x| x.planar).map(|x| x.normal);
    let round = face.filter(|x| !x.planar && !x.cone && x.ball.is_none()).and_then(|x| x.axis.zip(x.radius));
    Spot { at, kind: "face", direction, radius: round.map(|r| r.1), comp: comp_of(cad, &Sel::Face(f)), port: None, axis: round.map(|r| r.0), item: None }
}

/// The ports of the components that are shown, but for what the open
/// feature makes itself.
fn ports(cad: &Cad) -> Vec<Spot> {
    let Some(a) = cad.asm.as_ref().filter(|_| cad.in_assembly()) else { return vec![] };
    let shown = a.a.comps.iter().filter(|c| !c.hidden && !c.suppressed && !super::feature::makes(cad, c.id));
    shown.flat_map(|c| super::edit::ports(&a.a, c).into_iter().map(|p| Spot { at: DVec3::from_array(p.at), kind: "port", direction: Some(DVec3::from_array(p.direction)), radius: None, comp: Some(c.id), port: Some(p), axis: None, item: None })).collect()
}

/// A port of a component, by its name.
pub fn port(cad: &Cad, comp: u32, name: &str) -> Option<Spot> {
    let a = &cad.asm.as_ref().filter(|_| cad.in_assembly())?.a;
    let p = super::edit::ports(a, a.comp(comp)?).into_iter().find(|p| p.name == name)?;
    Some(Spot { at: DVec3::from_array(p.at), kind: "port", direction: Some(DVec3::from_array(p.direction)), radius: None, comp: Some(comp), port: Some(p), axis: None, item: None })
}

/// The step places in the open are rounded to: 1, 2 or 5 of a power of
/// ten, some pixels wide.
fn step(px: f64) -> f64 {
    let want = (px * 6.0).max(1e-3);
    let ten = 10f64.powf(want.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= want).unwrap_or(ten * 10.0)
}

/// A place in the open under the pointer.
fn open_place(vi: &ViewInfo, cur: Vec2, last: Option<DVec3>, square: bool) -> Option<DVec3> {
    let (o, d) = vi.ray(cur);
    let (o, d) = (o.as_dvec3(), d.as_dvec3().try_normalize()?);
    let step = step(vi.px());
    if let (Some(l), true) = (last, square) {
        // The point of each line through the last one that is nearest to
        // the pointer's ray, and how far off it looks.
        let best = [DVec3::X, DVec3::Y, DVec3::Z]
            .into_iter()
            .filter(|a| a.dot(d).abs() < 0.985)
            .map(|a| {
                let (w, b) = (l - o, a.dot(d));
                let t = (b * d.dot(w) - a.dot(w)) / (1.0 - b * b);
                (a, t, vi.to_screen_d(l + a * t).distance(cur))
            })
            .min_by(|x, y| x.2.total_cmp(&y.2))?;
        let t = (best.1 / step).round() * step;
        return (t != 0.0).then(|| l + best.0 * t);
    }
    // On the plane through the last point that is seen the flattest.
    let l = last.unwrap_or(DVec3::ZERO);
    let n = [DVec3::Z, DVec3::Y, DVec3::X].into_iter().max_by(|a, b| a.dot(d).abs().total_cmp(&b.dot(d).abs()))?;
    let p = o + d * ((l - o).dot(n) / d.dot(n));
    let round = |x: f64, keep: f64, across: f64| if across > 0.5 { keep } else { (x / step).round() * step };
    Some(DVec3::new(round(p.x, l.x, n.x), round(p.y, l.y, n.y), round(p.z, l.z, n.z)))
}

/// A point of a plan under the pointer, where nothing is before it: the end
/// of a line or the middle of an arc, or else a point on a line.
fn on_plan(cad: &Cad, vi: &ViewInfo, cur: Vec2) -> Option<Spot> {
    let near = vi.reach.max(1.0);
    let mut best: Option<(f32, Spot)> = None;
    let mut take = |far: f32, at: DVec3, kind: &'static str, comp: u32| {
        if best.as_ref().is_none_or(|b| far < b.0) {
            best = Some((far, Spot { at, kind, direction: None, radius: None, comp: Some(comp), port: None, axis: None, item: None }));
        }
    };
    for (comp, pose, lines) in crate::assembly::plans(cad) {
        for l in lines.iter().filter(|l| !l.letter) {
            for p in [l.pts.first(), l.pts.last(), l.center.as_ref()].into_iter().flatten() {
                let p = pose.point(*p);
                let d = vi.to_screen_d(p).distance(cur);
                if d < 9.0 * near {
                    // Before any point on a line.
                    take(d - 100.0, p, "vertex", comp);
                }
            }
            for w in l.pts.windows(2) {
                let (p, q) = (pose.point(w[0]), pose.point(w[1]));
                let (a, b) = (vi.to_screen_d(p), vi.to_screen_d(q));
                let t = ((cur - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
                let d = a.lerp(b, t).distance(cur);
                if d < 5.0 * near {
                    take(d, p.lerp(q, t as f64), "edge", comp);
                }
            }
        }
    }
    let s = best?.1;
    // Not through what stands in front of it.
    let hidden = crate::view::pick_face(cad, vi, cur).is_some_and(|(_, t)| {
        let (o, d) = vi.ray(cur);
        let face = (o + d * t).as_dvec3();
        (s.at - face).dot(d.as_dvec3()) > 1.0 + vi.px() * 4.0
    });
    (!hidden).then_some(s)
}

/// What a click here would pick.
fn under(cad: &Cad, vi: &ViewInfo, cur: Vec2, last: Option<DVec3>, square: bool) -> Option<Spot> {
    // A port comes before what it is on.
    let port = ports(cad).into_iter().map(|s| (vi.to_screen_d(s.at).distance(cur), s)).filter(|x| x.0 < 13.0 * vi.reach.max(1.0)).min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, s)) = port {
        return Some(s);
    }
    // The ends, middles of arcs and lines of a plan (a DXF under the
    // assembly) are there to be drawn to.
    if let Some(s) = on_plan(cad, vi, cur) {
        return Some(s);
    }
    // What the points themselves make is not something to put them on: a
    // place on it, as where a valve goes in a pipe, is just a place.
    if let (false, Some(Sel::Face(f))) = (square, crate::view::pick_part(cad, vi, cur, false)) {
        if comp_of(cad, &Sel::Face(f)).is_some_and(|c| super::feature::makes(cad, c)) {
            let (_, t) = crate::view::pick_face(cad, vi, cur)?;
            let (o, d) = vi.ray(cur);
            return Some(Spot::free((o + d * t).as_dvec3()));
        }
    }
    let hit = crate::view::pick_part(cad, vi, cur, false).filter(|s| !comp_of(cad, s).is_some_and(|c| super::feature::makes(cad, c)));
    match hit {
        Some(Sel::Edge(e)) => {
            let edge = cad.out.edges.get(e)?;
            let r = edge.edge_ref();
            let end = [r.a, r.b].into_iter().find(|p| vi.to_screen_d(*p).distance(cur) < 9.0 * vi.reach.max(1.0));
            if let Some(s) = center(cad, e) {
                return Some(s);
            }
            let comp = comp_of(cad, &Sel::Edge(e));
            if let Some(at) = end {
                return Some(Spot { at, kind: "vertex", direction: None, radius: None, comp, port: None, axis: None, item: None });
            }
            let on = |w: &[DVec3]| {
                let (a, b) = (vi.to_screen_d(w[0]), vi.to_screen_d(w[1]));
                let t = ((cur - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
                (w[0].lerp(w[1], t as f64), a.lerp(b, t).distance(cur))
            };
            let at = edge.fine.windows(2).map(on).min_by(|a, b| a.1.total_cmp(&b.1))?.0;
            Some(Spot { at, kind: "edge", direction: None, radius: None, comp, port: None, axis: None, item: None })
        }
        Some(Sel::Face(f)) => {
            let (_, t) = crate::view::pick_face(cad, vi, cur)?;
            let (o, d) = vi.ray(cur);
            Some(on_face(cad, f, (o + d * t).as_dvec3()))
        }
        _ => open_place(vi, cur, last, square).map(Spot::free),
    }
}

/// How near the pointer has to be to a point to take hold of it.
const GRIP: f32 = 9.0;

/// The pointer while points are picked: a click is a new one, and one that
/// is there goes where it is dragged. True: it is taken.
pub fn input(cad: &mut Cad, vi: &ViewInfo, cur: Vec2, click: bool, down: bool) -> bool {
    let Some(p) = &cad.points else { return false };
    if !down && p.held.is_some() || p.held.is_some_and(|h| h.0 >= p.spots.len()) {
        if let Some(p) = cad.points.as_mut() {
            p.held = None;
        }
        return true;
    }
    if let Some((n, from)) = p.held {
        // The next one of a path is square to the one before it, or after.
        let beside = if p.path { n.checked_sub(1).or(Some(n + 1)).and_then(|k| p.spots.get(k)).map(|s| s.at) } else { None };
        let (was, square) = (p.spots[n].clone(), beside.is_some());
        if cur.distance(from) < 4.0 {
            return true;
        }
        let spot = under(cad, vi, cur, beside.or(Some(was.at)), square);
        cad.hover = None;
        if let (Some(p), Some(mut s)) = (cad.points.as_mut(), spot) {
            // It moves from the first step on.
            p.held = Some((n, Vec2::splat(f32::INFINITY)));
            s.item = was.item;
            p.hot = Some(s.clone());
            p.spots[n] = s;
        }
        return true;
    }
    let grip = p.spots.iter().enumerate().map(|(n, s)| (n, vi.to_screen_d(s.at).distance(cur))).filter(|x| x.1 < GRIP * vi.reach.max(1.0)).min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((n, _)) = grip.filter(|_| p.owner != super::library::OWNER) {
        cad.hover = None;
        if let Some(p) = cad.points.as_mut() {
            p.hot = p.spots.get(n).cloned();
            p.held = click.then_some((n, cur));
        }
        return true;
    }
    let full = p.max.is_some_and(|m| p.spots.len() >= m);
    let (last, square) = (p.spots.last().map(|s| s.at), p.path);
    let spot = if full { None } else { under(cad, vi, cur, last, square) };
    let spot = spot.filter(|s| last.is_none_or(|l| l.distance(s.at) > 1e-6));
    cad.hover = None;
    if let Some(p) = cad.points.as_mut() {
        if click {
            p.spots.extend(spot);
            p.hot = None;
        } else {
            p.hot = spot;
        }
    }
    true
}

/// The points, and the lines between them.
pub fn draw(cad: Res<Cad>, vi: Res<ViewInfo>, mut g: Gizmos<crate::scene::Overlay>) {
    let Some(p) = cad.points.as_ref().filter(|_| !cad.home && !cad.in_drawing) else { return };
    let (set, hot) = (crate::prefs::select(), crate::prefs::hover());
    // Where things connect: a ring, and which way it faces.
    for s in ports(&cad) {
        let at = s.at.as_vec3();
        let r = vi.scale * vi.magnify(vi.depth(at)) * 7.0;
        if let Some(d) = s.direction.map(|d| d.as_vec3()) {
            g.circle(Isometry3d::new(at, Quat::from_rotation_arc(Vec3::Z, d.normalize_or(Vec3::Z))), r, Color::srgb(0.0, 0.62, 0.35));
            g.arrow(at, at + d * r * 3.2, Color::srgb(0.0, 0.62, 0.35));
        }
    }
    let mut dot = |at: DVec3, color: Color| {
        let at = at.as_vec3();
        let r = vi.scale * vi.magnify(vi.depth(at)) * 4.5;
        for k in 1..=4 {
            g.circle(Isometry3d::new(at, vi.rot), r * k as f32 / 4.0, color);
        }
    };
    for s in &p.spots {
        dot(s.at, set);
    }
    if let Some(s) = &p.hot {
        dot(s.at, hot);
    }
    if let Some((at, d, r)) = p.sleeve {
        // The part lies along the pipe.
        let (at, d, r) = (at.as_vec3(), d.as_vec3().normalize_or(Vec3::Z), r as f32 * 1.25);
        let turn = Quat::from_rotation_arc(Vec3::Z, d);
        for k in [-1.6, -1.2, 0.0, 1.2, 1.6] {
            g.circle(Isometry3d::new(at + d * r * k, turn), r * if k == 0.0 { 1.35 } else { 1.0 }, hot);
        }
        for k in 0..8 {
            let out = turn * Quat::from_rotation_z(k as f32 * std::f32::consts::FRAC_PI_4) * Vec3::X * r;
            g.line(at + out - d * r * 1.6, at + out + d * r * 1.6, hot);
        }
        g.line(at - d * r * 4.0, at + d * r * 4.0, hot);
    }
    if p.path {
        g.linestrip(p.spots.iter().map(|s| s.at.as_vec3()), set);
        if let (Some(a), Some(b)) = (p.spots.last(), &p.hot) {
            g.line(a.at.as_vec3(), b.at.as_vec3(), hot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_round() {
        assert_eq!(step(0.1), 1.0);
        assert_eq!(step(0.3), 2.0);
        assert_eq!(step(1.0), 10.0);
    }

    /// In the open, a path goes on square to its last point.
    #[test]
    fn a_path_goes_on_square() {
        let vi = ViewInfo { rot: Quat::from_euler(EulerRot::XYZ, 0.9, 0.3, 0.5), scale: 1.0, viewport: Rect::new(0.0, 0.0, 800.0, 600.0), reach: 1.0, ..Default::default() };
        let last = DVec3::new(10.0, 20.0, 30.0);
        for to in [DVec3::new(150.0, 20.0, 30.0), DVec3::new(10.0, -80.0, 30.0), DVec3::new(10.0, 20.0, 160.0)] {
            // A little off the line, as a hand is.
            let cur = vi.to_screen_d(to) + Vec2::new(1.5, -1.0);
            let p = open_place(&vi, cur, Some(last), true).unwrap();
            assert!(p.distance(to) < 1e-6, "{p} for {to}");
        }
    }

    /// The middle of a round edge, and the way out of the face there.
    #[test]
    fn a_rim_gives_its_middle() {
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        crate::mcp::perform(&mut cad, &mut k, "cylinder", &json!({"base": [5, 6, 0], "diameter": 20, "height": 40}));
        let s = known(&cad, DVec3::new(5.0, 6.0, 40.0));
        assert_eq!(s.kind, "center");
        assert_eq!(s.direction.map(|d| d.round()), Some(DVec3::Z));
        assert!((s.radius.unwrap() - 10.0).abs() < 1e-3);
        assert_eq!(known(&cad, DVec3::new(5.0, 6.0, 500.0)).kind, "free");
    }
}
