//! The View Palette, as SolidWorks has it in the Task Pane of a drawing:
//! a model (the drawing's own, a part of its assembly, a part open in
//! another window, or a file), and its standard views as small pictures,
//! dragged onto the sheet (or clicked, then placed with a click).

use bevy_egui::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use mendy_document::DVec3;

use super::{Dwg, Tool};
use crate::state::Cad;

/// Width and height of a picture, in points.
const CELL: (f32, f32) = (112.0, 84.0);
/// Pixels drawn for each point, so that the pictures are sharp.
const DENSITY: f32 = 2.0;

pub struct Palette {
    pub open: bool,
    /// The model chosen: 0 the drawing's own, else one of `Dwg::models`.
    pub model: u32,
    /// The pictures, and the model and shape they were made of.
    pub(super) pics: Option<((u32, u64), Vec<egui::TextureHandle>)>,
    /// A view being dragged from it onto the sheet.
    pub dropping: Option<(DVec3, DVec3)>,
}

impl Default for Palette {
    fn default() -> Self {
        Palette { open: true, model: 0, pics: None, dropping: None }
    }
}

/// The views it offers: name, right and up on the paper.
pub fn views() -> Vec<(&'static str, DVec3, DVec3)> {
    let (x, y, z) = (DVec3::X, DVec3::Y, DVec3::Z);
    let looking = |n: DVec3| {
        let n = n.normalize();
        let r = y.cross(n).normalize();
        (r, n.cross(r))
    };
    let iso = super::isometric();
    let di = looking(DVec3::new(1.0, 0.55, 1.0));
    let tri = looking(DVec3::new(0.45, 0.4, 0.8));
    vec![
        ("Front", x, y),
        ("Back", -x, y),
        ("Left", z, y),
        ("Right", -z, y),
        ("Top", x, -z),
        ("Bottom", x, z),
        ("Isometric", iso.0, iso.1),
        ("Dimetric", di.0, di.1),
        ("Trimetric", tri.0, tri.1),
    ]
}


/// The Task Pane on the right with the View Palette.
pub(super) fn panel(root: &mut egui::Ui, dwg: &mut Dwg, cad: &mut Cad) {
    if !dwg.palette.open || dwg.format {
        return;
    }
    let line = Color32::from_rgb(200, 204, 210);
    egui::Panel::right("dwg_palette").resizable(true).default_size(CELL.0 * 2.0 + 30.0).min_size(CELL.0 + 24.0).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 251)).inner_margin(6).stroke(Stroke::new(1.0, line))).show(root, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("View Palette").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("×").on_hover_text("Close the View Palette (Drawing tab ▸ View Palette opens it)").clicked() {
                    dwg.palette.open = false;
                }
            });
        });
        ui.add_space(2.0);
        // The model: the drawing's own, a part of its assembly, one open in
        // another window, or a file.
        if dwg.palette.model != 0 && !dwg.models.contains_key(&dwg.palette.model) {
            dwg.palette.model = 0;
        }
        let choices = dwg.choices(cad);
        let now = if dwg.palette.model == 0 { super::models::Choice::Own } else { super::models::Choice::Model(dwg.palette.model) };
        let name = choices.iter().find(|c| c.0 == now).map_or(String::new(), |c| c.1.clone());
        let mut picked = None;
        let mut browse = false;
        ui.horizontal(|ui| {
            let wide = ui.available_width() - if crate::platform::WEB { 0.0 } else { 30.0 };
            egui::ComboBox::from_id_salt("palette_model").selected_text(name.as_str()).width(wide).show_ui(ui, |ui| {
                for (c, label) in &choices {
                    let text = match c {
                        super::models::Choice::Own => format!("{label} (this drawing's)"),
                        super::models::Choice::AsmPart(_) => format!("{label} (in the assembly)"),
                        super::models::Choice::Tab(_) => format!("{label} (open)"),
                        super::models::Choice::Model(_) => label.clone(),
                    };
                    if ui.selectable_label(*c == now, text).clicked() {
                        picked = Some(c.clone());
                    }
                }
            });
            if !crate::platform::WEB && ui.button("…").on_hover_text("Browse: a part file to draw").clicked() {
                browse = true;
            }
        });
        if let Some(c) = picked {
            match dwg.choose(cad, &c) {
                Some(id) => dwg.palette.model = id,
                None => cad.set_status("That model is no longer open."),
            }
        }
        if browse {
            crate::platform::open(crate::platform::Pick::DrawingModel);
        }
        ui.label(RichText::new("Drag a view onto the sheet, or click it and then click the sheet.").weak().small());
        ui.add_space(4.0);
        let list = views();
        let pics = pictures(ui.ctx(), dwg, cad, &list);
        egui::ScrollArea::vertical().id_salt("palette_views").auto_shrink([false, false]).show(ui, |ui| {
            let columns = ((ui.available_width() + 6.0) / (CELL.0 + 6.0)).floor().max(1.0) as usize;
            for row in list.chunks(columns).enumerate() {
                ui.horizontal(|ui| {
                    for (i, (label, r, u)) in row.1.iter().enumerate() {
                        let k = row.0 * columns + i;
                        let (rect, resp) = ui.allocate_exact_size(vec2(CELL.0, CELL.1 + 18.0), Sense::click_and_drag());
                        let p = ui.painter();
                        let pic = Rect::from_min_size(rect.min, vec2(CELL.0, CELL.1));
                        let on = resp.hovered() || resp.dragged() || dwg.palette.dropping == Some((*r, *u)) || dwg.tool == Tool::View(*r, *u);
                        p.rect(pic, 2.0, Color32::WHITE, Stroke::new(if on { 2.0 } else { 1.0 }, if on { Color32::from_rgb(40, 110, 210) } else { line }), egui::StrokeKind::Inside);
                        if let Some(t) = pics.get(k) {
                            p.image(t.id(), pic.shrink(2.0), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        p.text(pos2(rect.center().x, pic.bottom() + 9.0), egui::Align2::CENTER_CENTER, format!("*{label}"), egui::FontId::proportional(11.5), ui.visuals().text_color());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text(format!("{label}: drag it onto the sheet"));
                        if resp.drag_started() {
                            dwg.palette.dropping = Some((*r, *u));
                            dwg.set_tool(Tool::View(*r, *u));
                            dwg.view_model = dwg.palette.model;
                        }
                        if resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        }
                        if resp.clicked() {
                            dwg.set_tool(Tool::View(*r, *u));
                            dwg.view_model = dwg.palette.model;
                            cad.set_status(format!("{label}: click where to place the view."));
                        }
                    }
                });
                ui.add_space(4.0);
            }
        });
    });
}

/// The pictures of the views, made again when the model changes: of a large
/// one a few in each frame, after the views of the sheet.
fn pictures(ctx: &egui::Context, dwg: &mut Dwg, cad: &Cad, list: &[(&str, DVec3, DVec3)]) -> Vec<egui::TextureHandle> {
    let id = dwg.palette.model;
    let (out, color, version) = match dwg.models.get(&id) {
        Some(m) if id != 0 => (&m.out, m.doc.color, m.version),
        _ => (&cad.out, cad.doc.color, cad.shape_version),
    };
    let key = (id, version);
    let mut pics = dwg.palette.pics.take().filter(|p| p.0 == key).map_or(vec![], |p| p.1);
    let began = bevy::platform::time::Instant::now();
    let (w, h) = ((CELL.0 * DENSITY) as usize, (CELL.1 * DENSITY) as usize);
    while pics.len() < list.len() && cad.loading.is_none() && began.elapsed().as_millis() < 60 {
        let (name, r, u) = list[pics.len()];
        pics.push(ctx.load_texture(format!("palette {name}"), picture(out, r, u, w, h, color), egui::TextureOptions::LINEAR));
    }
    if pics.len() < list.len() {
        ctx.request_repaint();
    }
    dwg.palette.pics = Some((key, pics.clone()));
    pics
}

/// The model seen along `r × u`, shaded, with its visible edges, on white.
pub fn picture(out: &mendy_kernel::BuildOutput, r: DVec3, u: DVec3, w: usize, h: usize, color: [f32; 3]) -> egui::ColorImage {
    let mut px = vec![Color32::WHITE; w * h];
    let m = &out.mesh;
    if m.positions.is_empty() {
        return egui::ColorImage::new([w, h], px);
    }
    let n = r.cross(u);
    let flat = |p: [f32; 3]| {
        let p = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
        (p.dot(r), p.dot(u), p.dot(n))
    };
    let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in &m.positions {
        let (x, y, _) = flat(*p);
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    }
    let margin = 6.0 * DENSITY as f64;
    let s = ((w as f64 - 2.0 * margin) / (hi.0 - lo.0).max(1e-9)).min((h as f64 - 2.0 * margin) / (hi.1 - lo.1).max(1e-9));
    let (cx, cy) = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
    let to_px = |x: f64, y: f64| (w as f64 / 2.0 + (x - cx) * s, h as f64 / 2.0 - (y - cy) * s);
    let mut depth = vec![f64::NEG_INFINITY; w * h];
    let light = (n * 0.75 + u * 0.55 - r * 0.3).normalize();
    let base = color.map(|c| c as f64);
    for t in m.indices.chunks_exact(3) {
        let q = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
        let world = q.map(|p| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
        let normal = (world[1] - world[0]).cross(world[2] - world[0]).normalize_or_zero();
        let bright = 0.35 + 0.65 * normal.dot(light).abs();
        let shade = Color32::from_rgb(((base[0] * bright).min(1.0) * 255.0) as u8, ((base[1] * bright).min(1.0) * 255.0) as u8, ((base[2] * bright).min(1.0) * 255.0) as u8);
        let v = q.map(|p| {
            let (x, y, z) = flat(p);
            let (a, b) = to_px(x, y);
            (a, b, z)
        });
        let (x0, x1) = (v.iter().map(|p| p.0).fold(f64::INFINITY, f64::min).floor().max(0.0) as usize, v.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max).ceil().min(w as f64 - 1.0) as usize);
        let (y0, y1) = (v.iter().map(|p| p.1).fold(f64::INFINITY, f64::min).floor().max(0.0) as usize, v.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max).ceil().min(h as f64 - 1.0) as usize);
        let area = (v[1].0 - v[0].0) * (v[2].1 - v[0].1) - (v[2].0 - v[0].0) * (v[1].1 - v[0].1);
        if area.abs() < 1e-12 || x0 > x1 || y0 > y1 {
            continue;
        }
        for yy in y0..=y1 {
            for xx in x0..=x1 {
                let (fx, fy) = (xx as f64 + 0.5, yy as f64 + 0.5);
                let w0 = ((v[1].0 - fx) * (v[2].1 - fy) - (v[2].0 - fx) * (v[1].1 - fy)) / area;
                let w1 = ((v[2].0 - fx) * (v[0].1 - fy) - (v[0].0 - fx) * (v[2].1 - fy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * v[0].2 + w1 * v[1].2 + w2 * v[2].2;
                let k = yy * w + xx;
                if z > depth[k] {
                    depth[k] = z;
                    px[k] = shade;
                }
            }
        }
    }
    // The edges in front, dark over the shading.
    let extent = (hi.0 - lo.0).max(hi.1 - lo.1).max(1e-9);
    let bias = extent * 0.01;
    let ink = Color32::from_rgb(40, 44, 52);
    for e in &out.edges {
        for seg in e.points.windows(2) {
            let (a, b) = (flat([seg[0].x as f32, seg[0].y as f32, seg[0].z as f32]), flat([seg[1].x as f32, seg[1].y as f32, seg[1].z as f32]));
            let (pa, pb) = (to_px(a.0, a.1), to_px(b.0, b.1));
            let steps = ((pb.0 - pa.0).abs().max((pb.1 - pa.1).abs()).ceil() as usize).max(1);
            for i in 0..=steps {
                let t = i as f64 / steps as f64;
                let (x, y, z) = (pa.0 + (pb.0 - pa.0) * t, pa.1 + (pb.1 - pa.1) * t, a.2 + (b.2 - a.2) * t);
                if x < 0.0 || y < 0.0 || x >= w as f64 || y >= h as f64 {
                    continue;
                }
                let k = y as usize * w + x as usize;
                if z >= depth[k] - bias {
                    px[k] = ink;
                }
            }
        }
    }
    egui::ColorImage::new([w, h], px)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two squares, one behind the other: the front one is what the picture shows.
    #[test]
    fn the_nearer_face_is_drawn() {
        let mut out = mendy_kernel::BuildOutput::default();
        let square = |z: f32, half: f32| [[-half, -half, z], [half, -half, z], [half, half, z], [-half, half, z]];
        for (i, q) in [square(0.0, 10.0), square(5.0, 4.0)].iter().enumerate() {
            let at = out.mesh.positions.len() as u32;
            out.mesh.positions.extend_from_slice(q);
            out.mesh.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 4]);
            out.mesh.indices.extend_from_slice(&[at, at + 1, at + 2, at, at + 2, at + 3]);
            out.mesh.tri_face.extend_from_slice(&[i, i]);
        }
        let (w, h) = (100, 100);
        // Both squares face the eye, so front and back look alike in the middle.
        let front = picture(&out, DVec3::X, DVec3::Y, w, h, [1.0, 0.0, 0.0]);
        let back = picture(&out, -DVec3::X, DVec3::Y, w, h, [1.0, 0.0, 0.0]);
        let mid = (h / 2) * w + w / 2;
        let corner = 2 * w + 2;
        assert_ne!(front.pixels[mid], Color32::WHITE);
        assert_eq!(front.pixels[corner], Color32::WHITE);
        assert_eq!(front.pixels[mid], back.pixels[mid], "flat faces facing the eye shade alike");
        // Tilt the small square so it shades differently: from the front it
        // covers the large one, from the back the large one covers it.
        let mut tilted = out.clone();
        for p in tilted.mesh.positions[4..].iter_mut() {
            p[2] = 5.0 + p[0];
        }
        let a = picture(&tilted, DVec3::X, DVec3::Y, w, h, [1.0, 0.0, 0.0]);
        let b = picture(&tilted, -DVec3::X, DVec3::Y, w, h, [1.0, 0.0, 0.0]);
        assert_ne!(a.pixels[mid], b.pixels[mid], "from the front the tilted square shows, from the back the flat one");
    }
}
