//! The View Selector: a large glass cube around the model while the
//! Orientation window is open. Its faces, its cut edges and its cut corners
//! turn the view to them; the sides that cannot be seen stand behind it, each
//! a plane along its side, moved away from the cube.

use bevy::prelude::{Quat, Vec3};
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Stroke, pos2, vec2};

use crate::camera::{StdView, usable_box};
use crate::commands::ViewRequest;
use crate::state::Cad;
use crate::view::ViewInfo;
use crate::view_aids::{FACES, inside};

/// How much of a face the edges and corners leave it, from its middle.
const FLAT: f32 = 0.81;
/// How much of its corners a face leaves to the cut corners of the cube.
const CUT: f32 = 0.2;
/// How far a cut corner behind the cube stands from it.
const AWAY_CORNER: f32 = 0.35;
/// How far the eye is from the middle of the cube, in halves of it.
const EYE: f32 = 20.0;
/// What the cube and the planes behind it take at most, in halves of it.
const REACH: f32 = 1.95;

/// How far the plane of a side that cannot be seen stands from the cube:
/// close to it seen along the plane, further the more it is behind.
fn away(z: f32) -> f32 {
    let b = (-z).max(0.0);
    0.15 + 0.4 * b + 0.7 * b * b
}

/// A part of the cube: the way it looks (one, two or three of the axes) and
/// its outline. (`flat` and `cut`: see [`FLAT`] and [`CUT`].)
pub fn parts(flat: f32, cut: f32) -> Vec<(Vec3, Vec<Vec3>)> {
    let mut out = vec![];
    for i in 0..27 {
        let d = Vec3::new((i % 3) as f32 - 1.0, (i / 3 % 3) as f32 - 1.0, (i / 9) as f32 - 1.0);
        let (on, free): (Vec<Vec3>, Vec<Vec3>) = Vec3::AXES.into_iter().partition(|a| d.dot(*a) != 0.0);
        let on: Vec<Vec3> = on.into_iter().map(|a| a * d.dot(a)).collect();
        // On the face of `a`, towards `b`: the end of a side of it.
        let side = flat - cut;
        out.push((d, match (&on[..], &free[..]) {
            ([a], [u, v]) => {
                [(-side, -flat), (side, -flat), (flat, -side), (flat, side), (side, flat), (-side, flat), (-flat, side), (-flat, -side)].map(|(i, j)| *a + *u * i + *v * j).to_vec()
            }
            ([a, b], [u]) => [(*a, *b, -side), (*a, *b, side), (*b, *a, side), (*b, *a, -side)].map(|(a, b, i)| a + b * flat + *u * i).to_vec(),
            ([a, b, c], []) => [(*a, *c, *b), (*a, *b, *c), (*b, *a, *c), (*b, *c, *a), (*c, *b, *a), (*c, *a, *b)].map(|(a, b, c)| a + b * flat + c * side).to_vec(),
            _ => continue,
        }));
    }
    out
}

/// What is seen from there: "Front", "Front Top", "Front Top Left".
pub fn name(d: Vec3) -> String {
    if d == Vec3::ONE {
        return StdView::Isometric.label().to_string();
    }
    // Front or back first, then top or bottom, then the side.
    let mut names: Vec<(i32, &str)> = FACES.iter().filter(|f| f.0.dot(d) > 0.5).map(|f| (if f.0.z != 0.0 { 0 } else if f.0.y != 0.0 { 1 } else { 2 }, f.3.label())).collect();
    names.sort();
    names.into_iter().map(|n| n.1).collect::<Vec<_>>().join(" ")
}

pub fn request(d: Vec3) -> ViewRequest {
    match FACES.iter().find(|f| f.0 == d) {
        Some(f) => ViewRequest::Std(f.3),
        None => ViewRequest::From(d),
    }
}

#[derive(PartialEq)]
enum Kind {
    /// On the far side, seen through the glass.
    Far,
    Near,
    /// The plane of a side that cannot be seen, behind the cube.
    Behind,
}

struct Piece {
    dir: Vec3,
    outline: Vec<Pos2>,
    kind: Kind,
}

/// The cube on the screen, seen as the model is, `h` from its middle to a face.
/// With `back` only what is behind it, on the cube itself.
fn pieces(rot: Quat, c: Pos2, h: f32, back: bool) -> Vec<Piece> {
    let inv = rot.inverse();
    let screen = |v: Vec3| {
        let q = inv * v;
        let k = h * EYE / (EYE - q.z);
        c + vec2(q.x, -q.y) * k
    };
    let (mut far, mut near) = (vec![], vec![]);
    for (dir, outline) in parts(FLAT, CUT) {
        let seen = (Vec3::Z * EYE - inv * outline[0]).dot(inv * dir.normalize()) > 0.02;
        let seen = seen != back;
        let p = Piece { dir, outline: outline.into_iter().map(screen).collect(), kind: if seen { Kind::Near } else { Kind::Far } };
        if seen { near.push(p) } else { far.push(p) }
    }
    let mut all = vec![];
    for (dir, outline) in parts(FLAT, CUT).into_iter().filter(|_| !back) {
        let n = inv * dir.normalize();
        let away = match dir.length_squared() as i32 {
            // Not seen well enough on the cube, and not right behind it.
            1 if n.z <= 0.2 && n.truncate().length() >= 0.25 => away(n.z),
            // The corner straight across, where it comes out above or below.
            3 if n.z < -0.45 && n.x.abs() < 0.35 && n.y.abs() >= 0.5 => AWAY_CORNER,
            _ => continue,
        };
        all.push(Piece { dir, outline: outline.into_iter().map(|v| screen(v + dir.normalize() * away)).collect(), kind: Kind::Behind });
    }
    let hull = silhouette(&near);
    // A corner nearly all behind the cube would only be a splinter, and one
    // that meets a plane, as looking straight at a face, is left to the plane.
    let planes: Vec<Vec<Pos2>> = all.iter().filter(|p: &&Piece| p.dir.length_squared() == 1.0).map(|p| p.outline.clone()).collect();
    all.retain(|p| p.dir.length_squared() == 1.0 || !planes.iter().any(|o| meet(o, &p.outline)) && outside(&p.outline, &hull).iter().map(|o| area(o)).sum::<f32>() > 0.03 * h * h);
    all.append(&mut far);
    all.append(&mut near);
    all
}

/// The outline of the cube on the screen, around all it shows.
fn silhouette(all: &[Piece]) -> Vec<Pos2> {
    let mut p: Vec<Pos2> = all.iter().filter(|p| p.kind == Kind::Near).flat_map(|p| p.outline.iter().copied()).collect();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |it: &mut dyn Iterator<Item = Pos2>| {
        let mut h: Vec<Pos2> = vec![];
        for q in it {
            while h.len() > 1 && left_of(h[h.len() - 2], h[h.len() - 1], q) <= 1e-3 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
        h
    };
    let mut hull = half(&mut p.iter().copied());
    hull.append(&mut half(&mut p.iter().rev().copied()));
    hull
}

fn area(o: &[Pos2]) -> f32 {
    (1..o.len().max(1) - 1).map(|i| left_of(o[0], o[i], o[i + 1]).abs() / 2.0).sum()
}

/// Above zero with `p` on the inner side of the edge from `a` to `b` of a
/// silhouette.
fn left_of(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

/// The part of a convex outline on one side of a line: the inner one, or with
/// `outer` the other.
fn cut(outline: &[Pos2], a: Pos2, b: Pos2, outer: bool) -> Vec<Pos2> {
    let side = |p: Pos2| left_of(a, b, p) * if outer { -1.0 } else { 1.0 };
    let mut out = vec![];
    for (i, p) in outline.iter().enumerate() {
        let q = outline[(i + 1) % outline.len()];
        let (s, t) = (side(*p), side(q));
        if s >= 0.0 {
            out.push(*p);
        }
        if s * t < 0.0 {
            out.push(*p + (q - *p) * (s / (s - t)));
        }
    }
    out
}

/// Whether two convex outlines have a part in common.
fn meet(a: &[Pos2], b: &[Pos2]) -> bool {
    // The way around `b`, which may be seen from its back.
    let back = (1..b.len() - 1).map(|i| left_of(b[0], b[i], b[i + 1])).sum::<f32>() < 0.0;
    let mut rest = a.to_vec();
    for (i, p) in b.iter().enumerate() {
        rest = cut(&rest, *p, b[(i + 1) % b.len()], back);
    }
    area(&rest) > 1.0
}

/// What is seen of an outline behind the cube: convex pieces that together
/// are all of it outside the silhouette.
fn outside(outline: &[Pos2], hull: &[Pos2]) -> Vec<Vec<Pos2>> {
    let (mut rest, mut out) = (outline.to_vec(), vec![]);
    for (i, a) in hull.iter().enumerate() {
        let b = hull[(i + 1) % hull.len()];
        let o = cut(&rest, *a, b, true);
        if o.len() > 2 {
            out.push(o);
        }
        rest = cut(&rest, *a, b, false);
        if rest.len() < 3 {
            break;
        }
    }
    out
}

/// The parts of a line outside the silhouette.
fn line_outside(p: Pos2, q: Pos2, hull: &[Pos2]) -> Vec<[Pos2; 2]> {
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for (i, a) in hull.iter().enumerate() {
        let b = hull[(i + 1) % hull.len()];
        let (s, t) = (left_of(*a, b, p), left_of(*a, b, q));
        if s < 0.0 && t < 0.0 {
            return vec![[p, q]];
        }
        if s < 0.0 {
            lo = lo.max(s / (s - t));
        } else if t < 0.0 {
            hi = hi.min(s / (s - t));
        }
    }
    if lo >= hi {
        return vec![[p, q]];
    }
    [(0.0, lo), (hi, 1.0)].into_iter().filter(|(a, b)| b - a > 1e-4).map(|(a, b)| [p + (q - p) * a, p + (q - p) * b]).collect()
}

/// From the middle of the cube to a face, to have a model this large inside:
/// its corners come to the cut corners of the cube.
const ROOM: f32 = 1.25;

/// The largest the cube may be in this view.
fn most(vp: egui::Rect) -> f32 {
    vp.width().min(vp.height()) / 2.0 / REACH
}

/// What the view was before it went back to make room for the cube, and the
/// scale it was given.
#[derive(Clone, Copy)]
struct Before {
    target: Vec3,
    rot: Quat,
    scale: f32,
    given: f32,
}

/// When it opens, the view goes back until the cube has room around the
/// model; closed with nothing chosen, the view is again what it was.
fn make_room(ctx: &egui::Context, vp: egui::Rect, vi: &ViewInfo, cad: &mut Cad, open: bool) {
    let id = egui::Id::new("view_selector_open");
    let was = ctx.data_mut(|d| d.get_temp::<bool>(id).unwrap_or(false));
    if was == open {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, open));
    let kept = egui::Id::new("view_selector_before");
    let before = ctx.data_mut(|d| {
        let b = d.get_temp::<Before>(kept);
        d.remove::<Before>(kept);
        b
    });
    if !open {
        if let Some(b) = before.filter(|b| cad.view_requests.is_empty() && b.rot.dot(vi.rot).abs() > 0.99999 && (vi.scale / b.given - 1.0).abs() < 0.01) {
            cad.view_requests.push(ViewRequest::Saved(b.target, b.rot, b.scale));
        }
        return;
    }
    let Some((lo, hi)) = usable_box(cad.out.bbox) else { return };
    let given = (hi - lo).max_element() / 2.0 * ROOM / most(vp).max(1.0);
    if given > vi.scale * 1.01 {
        ctx.data_mut(|d| d.insert_temp(kept, Before { target: vi.target, rot: vi.rot, scale: vi.scale, given }));
        cad.view_requests.push(ViewRequest::Saved((lo + hi) / 2.0, vi.rot, given));
    }
}

/// Where the cube is and how large: around the model, and all of it in the view.
fn place(cad: &Cad, vp: egui::Rect, vi: &ViewInfo) -> (Pos2, f32) {
    let most = most(vp);
    let (mut c, mut h) = (vp.center(), most);
    if let Some((lo, hi)) = usable_box(cad.out.bbox) {
        let p = vi.to_screen((lo + hi) / 2.0);
        c = pos2(p.x, p.y);
        h = ((hi - lo).max_element() / 2.0 / vi.scale.max(1e-9) * ROOM).clamp(most.min(110.0), most);
    }
    if !c.is_finite() {
        c = vp.center();
    }
    (c.clamp(vp.min + egui::Vec2::splat(h * REACH), vp.max - egui::Vec2::splat(h * REACH)), h)
}

/// Whether the View Selector is on the screen.
pub fn shown(cad: &Cad) -> bool {
    cad.view_selector || cad.orientation_popup && crate::prefs::get().view_selector
}

/// Closes the Orientation window and the View Selector.
pub fn close(cad: &mut Cad) {
    cad.orientation_popup = false;
    cad.view_selector = false;
}

/// Draws it and sees to a click on it. `free`: the pointer is in the view,
/// and nothing lies over it there. Whether the pointer is on the cube is
/// returned: the model behind is then not picked, though the view still turns.
pub fn show(ctx: &egui::Context, painter: &egui::Painter, vp: egui::Rect, vi: &ViewInfo, cad: &mut Cad, free: bool) -> bool {
    let open = shown(cad) && vp.width() >= 200.0 && vp.height() >= 200.0;
    make_room(ctx, vp, vi, cad, open);
    if !open {
        return false;
    }
    let (c, h) = place(cad, vp, vi);
    let all = pieces(vi.rot, c, h, ctx.input(|i| i.modifiers.alt));
    let pos = ctx.pointer_latest_pos().filter(|_| free);
    let hot = pos.and_then(|q| all.iter().rposition(|p| p.kind != Kind::Far && inside(&p.outline, q)));
    // On the background of the view, which the interface's theme does not turn.
    let painter = &crate::theme::keep(painter, vp);
    let dark = crate::looks::dark_view(cad);
    let line = if dark { Color32::from_rgb(200, 206, 216) } else { Color32::from_rgb(70, 76, 88) };
    let hull = silhouette(&all);
    for (i, p) in all.iter().enumerate() {
        let (fill, stroke) = match p.kind {
            _ if hot == Some(i) => (Color32::from_rgba_unmultiplied(70, 150, 230, 120), Stroke::new(1.5, Color32::from_rgb(30, 110, 200))),
            Kind::Far => (Color32::TRANSPARENT, Stroke::new(0.7, line.gamma_multiply(0.45))),
            Kind::Near => (Color32::from_rgba_unmultiplied(255, 255, 255, if dark { 22 } else { 84 }), Stroke::new(1.3, line)),
            Kind::Behind => (if dark { Color32::from_rgb(92, 98, 110) } else { Color32::from_rgb(202, 205, 211) }, Stroke::new(1.2, line)),
        };
        if p.kind == Kind::Behind {
            let mut mesh = egui::Mesh::default();
            for o in outside(&p.outline, &hull) {
                let first = mesh.vertices.len() as u32;
                for q in &o {
                    mesh.colored_vertex(*q, fill);
                }
                for k in 1..o.len() as u32 - 1 {
                    mesh.add_triangle(first, first + k, first + k + 1);
                }
            }
            painter.add(mesh);
            for (k, a) in p.outline.iter().enumerate() {
                for l in line_outside(*a, p.outline[(k + 1) % p.outline.len()], &hull) {
                    painter.line_segment(l, stroke);
                }
            }
            continue;
        }
        painter.add(egui::Shape::convex_polygon(p.outline.clone(), fill, stroke));
    }
    let Some(i) = hot else { return false };
    let dir = all[i].dir;
    preview(ctx, painter, vp, cad, dir);
    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    if ctx.input(|i| i.pointer.primary_clicked()) {
        cad.view_requests.push(request(dir));
        ctx.data_mut(|d| d.remove::<Before>(egui::Id::new("view_selector_before")));
        close(cad);
    }
    true
}

/// Up to how many triangles the model is drawn small as well.
const MOST: usize = 2_000_000;

/// The model as it will be seen, with the name of the view, at the upper left.
fn preview(ctx: &egui::Context, painter: &egui::Painter, vp: egui::Rect, cad: &Cad, dir: Vec3) {
    let (w, h) = (190.0, 160.0);
    let r = egui::Rect::from_min_size(vp.min + vec2(14.0, 14.0), vec2(w, h + 26.0));
    painter.rect(r, 3.0, Color32::WHITE, Stroke::new(1.0, Color32::from_rgb(130, 136, 148)), egui::StrokeKind::Outside);
    painter.text(r.min + vec2(9.0, 7.0), Align2::LEFT_TOP, name(dir), FontId::proportional(13.0), Color32::from_rgb(30, 34, 42));
    if cad.out.mesh.indices.len() / 3 > MOST {
        return;
    }
    type Kept = (u64, Vec<(Vec3, egui::TextureHandle)>);
    let id = egui::Id::new("view_selector_pictures");
    let mut kept: Kept = ctx.data(|d| d.get_temp(id)).filter(|k: &Kept| k.0 == cad.shape_version).unwrap_or((cad.shape_version, vec![]));
    let t = match kept.1.iter().find(|k| k.0 == dir) {
        Some(k) => k.1.clone(),
        None => {
            let rot = match request(dir) {
                ViewRequest::Std(v) => v.rotation(),
                _ => crate::camera::from_side(dir),
            };
            let image = crate::drawing::palette::picture(&cad.out, (rot * Vec3::X).as_dvec3(), (rot * Vec3::Y).as_dvec3(), w as usize * 2, h as usize * 2, cad.doc.color);
            let t = ctx.load_texture(format!("view {dir}"), image, egui::TextureOptions::LINEAR);
            kept.1.push((dir, t.clone()));
            ctx.data_mut(|d| d.insert_temp(id, kept));
            t
        }
    };
    painter.image(t.id(), egui::Rect::from_min_size(r.min + vec2(0.0, 25.0), vec2(w, h)).shrink(1.0), egui::Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cube_and_its_views() {
        // Six faces, twelve edges and eight corners, each flat and looked at
        // from where it faces.
        let all = parts(FLAT, CUT);
        let count = |n: f32| all.iter().filter(|p| p.0.length_squared() == n).count();
        assert_eq!((count(1.0), count(2.0), count(3.0)), (6, 12, 8));
        for (d, o) in &all {
            let n = (o[1] - o[0]).cross(o[2] - o[0]).normalize();
            assert!(n.dot(d.normalize()).abs() > 0.999, "{d}");
            assert!(o.iter().all(|p| (*p - o[0]).dot(n).abs() < 1e-5), "{d}");
            let rot = match request(*d) {
                ViewRequest::Std(v) => v.rotation(),
                ViewRequest::From(d) => crate::camera::from_side(d),
                _ => panic!(),
            };
            assert!((rot * Vec3::NEG_Z).dot(-d.normalize()) > 0.999, "{d}");
        }
        assert!(crate::camera::from_side(Vec3::ONE).dot(StdView::Isometric.rotation()).abs() > 0.99999);
        assert_eq!(name(Vec3::new(-1.0, 1.0, 1.0)), "Front Top Left");
        assert_eq!(name(Vec3::ONE), "Isometric");
    }

    #[test]
    fn hidden_sides_stand_behind_it() {
        let c = pos2(400.0, 300.0);
        for d in parts(FLAT, CUT).into_iter().map(|p| p.0) {
            let all = pieces(crate::camera::from_side(if d.x == 0.0 && d.z == 0.0 { d + Vec3::Z * 1e-3 } else { d }), c, 100.0, false);
            let hull = silhouette(&all);
            let behind: Vec<&Piece> = all.iter().filter(|p| p.kind == Kind::Behind && p.dir.length_squared() == 1.0).collect();
            // From a face the four around it, from an edge the two at its
            // ends and the two behind, from a corner the three behind.
            assert_eq!(behind.len(), if d.length_squared() == 3.0 { 3 } else { 4 }, "{d}");
            // Each comes out far enough to be clicked.
            for p in &behind {
                let a: f32 = outside(&p.outline, &hull).iter().map(|o| area(o)).sum();
                assert!(a > 1000.0, "{d} {} {a}", p.dir);
            }
            // All in reach, no two parts of the cube at the same place, and
            // the same for the planes; what is drawn of them is what is
            // outside the cube.
            assert!(all.iter().flat_map(|p| &p.outline).all(|p| (p.x - c.x).abs().max((p.y - c.y).abs()) <= 100.0 * REACH), "{d}");
            for x in (0..80).map(|i| i as f32 * 5.0 + 201.3) {
                for y in (0..80).map(|i| i as f32 * 5.0 + 101.7) {
                    let q = pos2(x, y);
                    let at = |k: Kind| all.iter().filter(|p| p.kind == k && inside(&p.outline, q)).count();
                    assert!(at(Kind::Near) <= 1 && at(Kind::Behind) <= 1, "{d} {x} {y}");
                    for p in &behind {
                        let drawn = outside(&p.outline, &hull).iter().any(|o| inside(o, q));
                        assert_eq!(drawn, inside(&p.outline, q) && !inside(&hull, q), "{d} {x} {y}");
                    }
                }
            }
            // The middle is the part looked at.
            assert!(inside(&all.iter().find(|p| p.kind == Kind::Near && p.dir == d).unwrap().outline, c), "{d}");
        }
    }

    #[test]
    fn a_corner_behind_comes_out_above() {
        // Seen from a little above, between front and right.
        let all = pieces(crate::camera::from_side(Vec3::new(0.66, 0.35, 0.66)), pos2(0.0, 0.0), 100.0, false);
        let behind: Vec<Vec3> = all.iter().filter(|p| p.kind == Kind::Behind).map(|p| p.dir).collect();
        assert_eq!(behind.len(), 4);
        assert!(behind.contains(&Vec3::new(-1.0, 1.0, -1.0)));
        // With Alt the back of the cube is what is picked.
        let back = pieces(crate::camera::from_side(Vec3::ONE), pos2(0.0, 0.0), 100.0, true);
        assert!(back.iter().all(|p| p.kind != Kind::Behind));
        assert_eq!(back.iter().find(|p| p.kind == Kind::Near && inside(&p.outline, pos2(0.0, 0.0))).map(|p| p.dir), Some(Vec3::NEG_ONE));
    }
}
