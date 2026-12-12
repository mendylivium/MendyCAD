//! Aids in the 3D view that are off unless asked for (System Options >
//! Display): a grid on the floor (the Top Plane), and a view cube with the
//! triad's axes, whose faces turn the view to them.

use bevy::gizmos::config::GizmoConfigGroup;
use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, FontId, Pos2, Stroke, pos2, vec2};

use crate::camera::StdView;
use crate::commands::ViewRequest;
use crate::state::Cad;
use crate::view::ViewInfo;

/// Lines of the floor grid: behind the model, not over it.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct FloorGrid;

/// The floor grid on the Top Plane, around what is looked at. Its cells
/// are a power of ten of millimeters, at least a few pixels apart; every
/// tenth line is stronger.
pub fn floor_grid(mut g: Gizmos<FloorGrid>, vi: Res<ViewInfo>, cad: Res<Cad>) {
    if !crate::prefs::get().floor_grid || cad.home || vi.viewport.width() < 2.0 {
        return;
    }
    let px = vi.px().max(1e-6) as f32;
    let step = 10f32.powf((px * 12.0).log10().ceil());
    let major = step * 10.0;
    // As far as the viewport reaches, and a little more.
    let reach = (vi.viewport.size().max_element() * px * 1.5).max(major * 2.0);
    let n = ((reach / major).ceil() as u32 * 2).clamp(2, 60);
    let o = Vec3::new((vi.target.x / major).round() * major, 0.0, (vi.target.z / major).round() * major);
    let dark = crate::theme::dark();
    let (minor_c, major_c) = if dark { (Color::srgba(0.75, 0.80, 0.88, 0.14), Color::srgba(0.75, 0.80, 0.88, 0.34)) } else { (Color::srgba(0.20, 0.25, 0.33, 0.16), Color::srgba(0.20, 0.25, 0.33, 0.40)) };
    // The grids are drawn on their XY plane: turned onto XZ.
    let at = Isometry3d::new(o, Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
    if (n * 10) <= 400 {
        g.grid(at, UVec2::splat(n * 10), Vec2::splat(step), minor_c);
    }
    g.grid(at, UVec2::splat(n), Vec2::splat(major), major_c);
}

/// The six faces: outward normal, the way along the label, the view.
const FACES: [(Vec3, Vec3, &str, StdView); 6] = [
    (Vec3::Z, Vec3::X, "FRONT", StdView::Front),
    (Vec3::NEG_Z, Vec3::NEG_X, "BACK", StdView::Back),
    (Vec3::X, Vec3::NEG_Z, "RIGHT", StdView::Right),
    (Vec3::NEG_X, Vec3::Z, "LEFT", StdView::Left),
    (Vec3::Y, Vec3::X, "TOP", StdView::Top),
    (Vec3::NEG_Y, Vec3::X, "BOTTOM", StdView::Bottom),
];

/// The view cube in the lower left of the viewport, with the axes of the
/// reference triad coming out of it, turned as the model is. A click on a
/// face looks at it.
pub fn view_cube(ctx: &egui::Context, vp: egui::Rect, vi: &ViewInfo, cad: &mut Cad) {
    if !crate::prefs::get().view_cube || vp.width() < 260.0 || vp.height() < 220.0 {
        return;
    }
    let size = 27.0;
    let c = pos2(vp.left() + 82.0, vp.bottom() - 82.0);
    let area = egui::Rect::from_center_size(c, egui::Vec2::splat(size * 5.4));
    egui::Area::new(egui::Id::new("view_cube")).fixed_pos(area.min).order(egui::Order::Middle).show(ctx, |ui| {
        let (rect, resp) = ui.allocate_exact_size(area.size(), egui::Sense::click());
        let p = ui.painter_at(rect);
        let inv = vi.rot.inverse();
        let to_screen = |w: Vec3| {
            let v = inv * w;
            c + vec2(v.x, -v.y) * size
        };
        // The axes, red X, green Y, blue Z as on the triad: those going away
        // are drawn first, the cube hides them where it is in front.
        let axes = [(Vec3::X, Color32::from_rgb(220, 40, 40), "X"), (Vec3::Y, Color32::from_rgb(40, 170, 40), "Y"), (Vec3::Z, Color32::from_rgb(40, 80, 230), "Z")];
        let axis = |a: Vec3, col: Color32, l: &str, from: f32| {
            // Seen end on it is only a dot, and would cover a label.
            if (inv * a).truncate().length() < 0.25 {
                return;
            }
            let tip = to_screen(a * 2.0);
            p.line_segment([to_screen(a * from), tip], Stroke::new(2.0, col));
            let out = (tip - c).normalized();
            p.text(tip + out * 7.0, egui::Align2::CENTER_CENTER, l, FontId::proportional(11.0), col);
        };
        for (a, col, l) in axes {
            if (inv * a).z < 0.0 {
                axis(a, col, l, 0.0);
            }
        }
        let hover = resp.hover_pos();
        let mut hit = None;
        for (n, u, label, view) in FACES {
            let facing = (inv * n).z;
            if facing <= 0.02 {
                continue;
            }
            let up = n.cross(u);
            let corners = [n - u - up, n + u - up, n + u + up, n - u + up].map(to_screen);
            let over = hover.is_some_and(|h| inside(&corners, h));
            if over {
                hit = Some(view);
            }
            let fill = if over { Color32::from_rgb(153, 201, 239) } else { Color32::from_rgb(236, 238, 242) };
            p.add(egui::Shape::convex_polygon(corners.to_vec(), fill, Stroke::new(1.0, Color32::from_rgb(120, 126, 138))));
            // The label lies on its face, turned with it; seen from the
            // side it is too thin to read, and left out.
            if facing > 0.3 {
                let along = to_screen(n + u) - to_screen(n);
                let angle = along.y.atan2(along.x);
                let font = FontId::proportional((9.5 * facing.sqrt()).max(7.0));
                let galley = p.layout_no_wrap(label.to_string(), font, Color32::from_rgb(20, 24, 30));
                let half = galley.size() / 2.0;
                let at = to_screen(n) - egui::emath::Rot2::from_angle(angle) * half;
                p.add(egui::epaint::TextShape::new(at, galley, Color32::from_rgb(20, 24, 30)).with_angle(angle));
            }
        }
        // Those coming nearer start where they leave the cube.
        for (a, col, l) in axes {
            if (inv * a).z >= 0.0 {
                axis(a, col, l, 1.0);
            }
        }
        if let Some(v) = hit {
            resp.clone().on_hover_text(format!("{} view", v.label()));
            if resp.clicked() {
                cad.view_requests.push(ViewRequest::Std(v));
            }
        }
    });
}

/// Is the point inside the convex polygon, whichever way round it goes?
fn inside(poly: &[Pos2], q: Pos2) -> bool {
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
