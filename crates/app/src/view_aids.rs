//! Aids in the 3D view that are off unless asked for (System Options >
//! Display): a grid on the Top Plane, or on the plane one sketches on, and a view cube with the
//! triad's axes, whose faces turn the view to them.

use bevy::gizmos::config::GizmoConfigGroup;
use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, FontId, Pos2, Stroke, pos2, vec2};

use crate::camera::StdView;
use crate::state::Cad;
use crate::view::ViewInfo;

/// Lines of the floor grid: behind the model, not over it.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct FloorGrid;

/// The two axes of the floor grid and the marks on them: a little wider.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct FloorAxes;

/// Fewest pixels between the finest lines, where they have faded out.
const FINEST_PX: f32 = 8.0;

/// The finest cell in millimeters for this many millimeters a pixel, a
/// power of ten, and how far it is on its way out: 0 when its lines are
/// FINEST_PX·10 apart and fully drawn, 1 when they are FINEST_PX apart
/// and gone.
fn grid_level(mm_per_px: f32) -> (f32, f32) {
    let l = (mm_per_px * FINEST_PX).max(1e-9).log10();
    let c = l.ceil();
    (10f32.powf(c), 1.0 - (c - l))
}

/// How a line is drawn, for its index k in cells of the finest size:
/// (how strong, 0 to 1; how much of a major line it is, 0 to 1). Every
/// tenth line belongs to the next size up, every hundredth to the one above
/// that. As the finest fade out (t to 1) the tenth lines turn from major to
/// minor, so that the picture is the same when the level changes: zooming
/// in, the cells inside grow into the main cells.
fn grid_weight(k: i64, t: f32) -> (f32, f32) {
    let s = t * t * (3.0 - 2.0 * t);
    if k % 100 == 0 {
        (1.0, 1.0)
    } else if k % 10 == 0 {
        (1.0, 1.0 - s)
    } else {
        (1.0 - s, 0.0)
    }
}

/// How much of the grid is left this far from its middle: whole to
/// `start`, gone at `end`, so that it dissolves instead of ending in a cut.
fn grid_fade(d: f32, start: f32, end: f32) -> f32 {
    if d <= start {
        1.0
    } else if d >= end {
        0.0
    } else {
        (end - d) / (end - start)
    }
}

/// The plane the grid lies on: the sketch's while one is open, else a floor
/// right under the model, level with the Top Plane (on it while there is no
/// model). While a feature is made it stays where it was (`held`), on the
/// sketch the command was started from as well: it goes back to the floor
/// once the command is done, and never moves with a preview. Its origin, the
/// two ways its lines run, and its normal.
pub(crate) fn grid_plane(cad: &Cad, held: &mut Option<mendy_document::Frame>) -> (Vec3, Vec3, Vec3, Vec3) {
    let floor = || {
        let f = mendy_document::StdPlane::Top.frame();
        // (Where the shadow lies, see `looks::shadow`: a hair lower than what
        // stands on it.)
        let low = cad.out.bbox.map_or(0.0, |(lo, hi)| lo.y - (hi.y - lo.y).max(lo.distance(hi) * 0.02) * 0.0021);
        mendy_document::Frame { origin: bevy::math::DVec3::new(0.0, low, 0.0), ..f }
    };
    let from = || cad.pm_from_sketch.and_then(|id| cad.out.frames.get(&id).copied());
    let f = match (&cad.sketch, &cad.pm, *held) {
        (Some(s), ..) => s.frame,
        (None, Some(_), Some(f)) => f,
        (None, Some(_), None) => from().unwrap_or_else(floor),
        _ => floor(),
    };
    *held = Some(f);
    let (x, y) = (f.x.as_vec3().normalize_or_zero(), f.y.as_vec3().normalize_or_zero());
    let n = x.cross(y).normalize_or_zero();
    if n != Vec3::ZERO {
        return (f.origin.as_vec3(), x, y, n);
    }
    (Vec3::ZERO, Vec3::X, Vec3::NEG_Z, Vec3::Y)
}

/// The color of an axis of the grid: of the triad's axis it runs along, and
/// on a plane at a slant red across and green up.
fn axis_color(d: Vec3, across: bool, light: bool) -> Vec3 {
    let c = if d.x.abs() > 0.999 {
        [0.86, 0.22, 0.20]
    } else if d.y.abs() > 0.999 {
        [0.20, 0.66, 0.25]
    } else if d.z.abs() > 0.999 {
        [0.22, 0.42, 0.95]
    } else if across {
        [0.86, 0.22, 0.20]
    } else {
        [0.20, 0.66, 0.25]
    };
    // (Lighter where the background is dark.)
    let c = Vec3::from(c);
    if light { c * 0.9 } else { c.lerp(Vec3::ONE, 0.22) }
}

/// The floor grid, around what is looked at, as in other CAD programs:
/// cells of a power of ten of millimeters with finer cells in them, which
/// grow into the main cells as one zooms in. It lies on the plane of the
/// sketch (`grid_plane`), square to the sketch's origin. Its lines are a
/// shade off the background, and it fades out away from the middle. The two
/// lines through its origin are axes: in color, with a mark at each line that
/// crosses them.
pub fn floor_grid(mut g: Gizmos<FloorGrid>, mut axes: Gizmos<FloorAxes>, vi: Res<ViewInfo>, cad: Res<Cad>, mut held: Local<Option<mendy_document::Frame>>) {
    let p = crate::prefs::get();
    if !p.floor_grid {
        *held = None;
    }
    if !p.floor_grid || cad.home || vi.viewport.width() < 2.0 {
        return;
    }
    let px = vi.px().max(1e-6) as f32;
    let fwd = vi.forward();
    let (origin, ax, ay, n) = grid_plane(&cad, &mut held);
    // The plane stretches as it is seen at a slant: the grid reaches as far
    // on it as the view is wide.
    let facing = fwd.dot(n);
    let slant = facing.abs().max(0.25);
    let reach = vi.viewport.height().max(1.0) * 0.5 * px / slant;
    let (start, end) = (0.6 * reach, 2.2 * reach);
    // The middle: where the line of sight through the target meets the
    // plane, or the target dropped onto it when looking along it.
    let height = (vi.target - origin).dot(n);
    let mid = if facing.abs() > 0.15 { vi.target + fwd * (-height / facing).clamp(-reach, reach) } else { vi.target };
    let mid = mid - n * (mid - origin).dot(n);
    // A shade off the background: darker on a light one, lighter on a dark.
    let light = !crate::looks::dark_view(&cad);
    let ink = if light { Vec3::new(0.10, 0.14, 0.22) } else { Vec3::new(0.86, 0.89, 0.95) };
    let (minor_a, major_a) = if light { (0.16, 0.32) } else { (0.12, 0.25) };
    let (step, t) = grid_level(px);
    // Lines along one way, spaced along the other, from the plane's origin.
    for (dir, off, across) in [(ax, ay, true), (ay, ax, false)] {
        let c0 = (mid - origin).dot(off);
        let along0 = (mid - origin).dot(dir);
        let (first, last) = (((c0 - end) / step).ceil() as i64, ((c0 + end) / step).floor() as i64);
        if last - first > 1600 {
            continue;
        }
        for k in first..=last {
            let (w, m) = grid_weight(k, t);
            let axis = k == 0;
            let a = if axis { 0.85 } else { w * (minor_a + (major_a - minor_a) * m) };
            let ink = if axis { axis_color(dir, across, light) } else { ink };
            // From the middle, across the lines.
            let c = k as f32 * step - c0;
            let half = (end * end - c * c).max(0.0).sqrt();
            if a < 0.003 || half <= 0.0 {
                continue;
            }
            // Whole where the grid is whole, then in pieces that fade.
            let solid = (start * start - c * c).max(0.0).sqrt();
            let from = c.abs().max(start);
            const N: usize = 6;
            let rim: Vec<(f32, f32)> = (0..=N)
                .map(|i| {
                    let d = from + (end - from) * i as f32 / N as f32;
                    ((d * d - c * c).max(0.0).sqrt(), a * grid_fade(d, start, end))
                })
                .collect();
            let base = origin + off * (k as f32 * step) + dir * along0;
            let at = |u: f32, a: f32| (base + dir * u, Color::srgba(ink.x, ink.y, ink.z, a));
            let mut pts: Vec<(Vec3, Color)> = rim.iter().rev().map(|&(u, a)| at(-u, a)).collect();
            if solid > 0.0 {
                pts.push(at(-solid, a));
                pts.push(at(solid, a));
            }
            pts.extend(rim.iter().map(|&(u, a)| at(u, a)));
            if axis {
                axes.linestrip_gradient(pts);
                continue;
            }
            g.linestrip_gradient(pts);
            // Marks on the other axis, where this line crosses it.
            let far = ((k as f32 * step - c0).powi(2) + along0 * along0).sqrt();
            let fade = grid_fade(far, start, end);
            // (Not those that have all but faded out, nor over the axis itself:
            // it would be broken there.)
            if w * fade > 0.12 {
                let half = px * (4.0 + 4.0 * m);
                let at = origin + off * (k as f32 * step);
                let c = axis_color(off, !across, light);
                for side in [dir, -dir] {
                    axes.line(at + side * px, at + side * half, Color::srgba(c.x, c.y, c.z, 0.85 * w * fade));
                }
            }
        }
    }
}

/// The six faces: outward normal, the way along the label, the view.
pub const FACES: [(Vec3, Vec3, &str, StdView); 6] = [
    (Vec3::Z, Vec3::X, "FRONT", StdView::Front),
    (Vec3::NEG_Z, Vec3::NEG_X, "BACK", StdView::Back),
    (Vec3::X, Vec3::NEG_Z, "RIGHT", StdView::Right),
    (Vec3::NEG_X, Vec3::Z, "LEFT", StdView::Left),
    (Vec3::Y, Vec3::X, "TOP", StdView::Top),
    (Vec3::NEG_Y, Vec3::X, "BOTTOM", StdView::Bottom),
];

/// How much of a face its edges leave it, from its middle, and how much of
/// that the corners take.
const FLAT: f32 = 0.74;
const CUT: f32 = 0.16;

/// The view cube in the lower left of the viewport, with the axes of the
/// reference triad along its edges from its back left bottom corner, turned
/// as the model is. A click on a face, a cut edge or a cut corner looks at it.
pub fn view_cube(ctx: &egui::Context, vp: egui::Rect, vi: &ViewInfo, cad: &mut Cad) {
    if !crate::prefs::get().view_cube || vp.width() < 260.0 || vp.height() < 220.0 {
        return;
    }
    let size = 27.0;
    let c = pos2(vp.left() + 82.0, vp.bottom() - 82.0);
    let area = egui::Rect::from_center_size(c, egui::Vec2::splat(size * 6.0));
    egui::Area::new(egui::Id::new("view_cube")).fixed_pos(area.min).order(egui::Order::Middle).show(ctx, |ui| {
        let (rect, resp) = ui.allocate_exact_size(area.size(), egui::Sense::click());
        let p = ui.painter_at(rect);
        let inv = vi.rot.inverse();
        let to_screen = |w: Vec3| {
            let v = inv * w;
            c + vec2(v.x, -v.y) * size
        };
        // The axes, red X, green Y, blue Z as on the triad, from the back
        // left bottom corner of the cube along its edges and out past it.
        // Where an edge is hidden, or the part past the cube goes away, it is
        // drawn first, and the cube covers it where it is in front.
        let axes = [(Vec3::X, Color32::from_rgb(220, 40, 40), "X"), (Vec3::Y, Color32::from_rgb(40, 170, 40), "Y"), (Vec3::Z, Color32::from_rgb(40, 80, 230), "Z")];
        // (Where the corner would be without its cut, and a little out, so
        // that they run by the cube and not into it.)
        let corner = Vec3::splat(-1.07);
        let seen = |n: Vec3| (inv * n).z > 0.02;
        let axis = |a: Vec3, col: Color32, l: &str, edge: bool, out: bool| {
            // Seen end on it is only a dot, and would cover a label.
            if (inv * a).truncate().length() < 0.25 {
                return;
            }
            let (o, end, tip) = (to_screen(corner), to_screen(corner - corner * a * 2.0), to_screen(corner + a * 3.0));
            if edge {
                p.line_segment([o, end], Stroke::new(2.0, col));
            }
            if out {
                p.line_segment([end, tip], Stroke::new(2.0, col));
                p.text(tip + (tip - o).normalized() * 7.0, egui::Align2::CENTER_CENTER, l, FontId::proportional(11.0), col);
            }
        };
        // The faces beside each axis's edge: the other two at the corner.
        let edge_seen = |a: Vec3| [Vec3::X, Vec3::Y, Vec3::Z].into_iter().filter(|b| *b != a).any(|b| seen(-b));
        for (a, col, l) in axes {
            axis(a, col, l, !edge_seen(a), (inv * a).z < 0.0);
        }
        // Its faces, and its cut edges and corners, each a view of its own.
        let hover = resp.hover_pos();
        let mut hit = None;
        for (d, outline) in crate::view_selector::parts(FLAT, CUT) {
            let facing = (inv * d.normalize()).z;
            if facing <= 0.02 {
                continue;
            }
            let outline: Vec<Pos2> = outline.into_iter().map(to_screen).collect();
            let over = hover.is_some_and(|h| inside(&outline, h));
            if over {
                hit = Some(d);
            }
            // The edges and corners a little darker, to be told from the faces.
            let plain = if d.length_squared() == 1.0 { Color32::from_rgb(236, 238, 242) } else { Color32::from_rgb(212, 217, 225) };
            let fill = if over { Color32::from_rgb(153, 201, 239) } else { plain };
            p.add(egui::Shape::convex_polygon(outline, fill, Stroke::new(0.8, Color32::from_rgb(120, 126, 138))));
        }
        for (n, u, label, _) in FACES {
            let facing = (inv * n).z;
            // The label lies on its face, turned with it; seen from the
            // side it is too thin to read, and left out.
            if facing > 0.3 {
                let along = to_screen(n + u) - to_screen(n);
                let angle = along.y.atan2(along.x);
                let font = FontId::proportional((8.0 * facing.sqrt()).max(6.5));
                let galley = p.layout_no_wrap(label.to_string(), font, Color32::from_rgb(20, 24, 30));
                let half = galley.size() / 2.0;
                let at = to_screen(n) - egui::emath::Rot2::from_angle(angle) * half;
                p.add(egui::epaint::TextShape::new(at, galley, Color32::from_rgb(20, 24, 30)).with_angle(angle));
            }
        }
        // Edges in sight, and the parts past the cube coming nearer.
        for (a, col, l) in axes {
            axis(a, col, l, edge_seen(a), (inv * a).z >= 0.0);
        }
        if let Some(v) = hit {
            resp.clone().on_hover_text(format!("{} view", crate::view_selector::name(v)));
            if resp.clicked() {
                cad.view_requests.push(crate::view_selector::request(v));
            }
        }
    });
}

/// Is the point inside the convex polygon, whichever way round it goes?
pub fn inside(poly: &[Pos2], q: Pos2) -> bool {
    let mut sign = 0.0f32;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let s = (b - a).x * (q - a).y - (b - a).y * (q - a).x;
        if s.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = s.signum();
        } else if s.signum() != sign {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_levels_hand_over_smoothly() {
        // Cells a power of ten, the finest at least FINEST_PX apart.
        let (s, t) = grid_level(0.05);
        assert!((s - 1.0).abs() < 1e-4 && (0.0..=1.0).contains(&t));
        // Just before and after a change of level, every line is drawn as
        // it was: the finest are gone, the tenth lines turned minor, the
        // hundredth stay major, and the new level starts that way.
        let mm = 10.0 / FINEST_PX;
        let (lo, t_lo) = grid_level(mm * 0.9999);
        let (hi, t_hi) = grid_level(mm * 1.0001);
        assert!((hi / lo - 10.0).abs() < 1e-3 && t_lo > 0.999 && t_hi < 0.001);
        for k in -300i64..=300 {
            let before = grid_weight(k, 1.0);
            let x = k as f32 * lo;
            let after = if k % 10 == 0 { grid_weight(k / 10, 0.0) } else { (0.0, 0.0) };
            assert!((before.0 - after.0).abs() < 1e-6 && (before.0 == 0.0 || (before.1 - after.1).abs() < 1e-6), "line at {x}");
        }
        assert_eq!(grid_fade(1.0, 2.0, 4.0), 1.0);
        assert_eq!(grid_fade(3.0, 2.0, 4.0), 0.5);
        assert_eq!(grid_fade(5.0, 2.0, 4.0), 0.0);
    }

    #[test]
    fn cube_faces_and_views() {
        // Each face's label runs across it, and the view looks at it.
        for (n, u, _, v) in FACES {
            assert!(n.dot(u).abs() < 1e-6);
            let look = v.rotation() * Vec3::NEG_Z;
            assert!(look.dot(-n) > 0.999, "{v:?}");
        }
        let sq = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
        assert!(inside(&sq, pos2(0.5, 0.5)) && !inside(&sq, pos2(1.5, 0.5)));
    }
}
