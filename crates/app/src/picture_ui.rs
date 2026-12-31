//! Sketch Picture (a picture on the sketch plane, to trace over) and Insert
//! DXF into the open sketch, as SolidWorks has them under Tools > Sketch Tools.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy_egui::egui;
use mendy_document::import::{Blob, dxf};
use mendy_document::sketch::SketchPicture;
use mendy_document::sketch_ops;
use mendy_document::{DVec2, FeatureKind};

use crate::icons::Icon;
use crate::platform::{self, Opened, Pick};
use crate::state::{Cad, Sel};

/// The bytes of a picked file, wherever they are.
pub(crate) fn bytes_of(f: Opened) -> Result<Vec<u8>, String> {
    match (f.path, f.bytes) {
        (Some(p), _) => std::fs::read(p).map_err(|e| e.to_string()),
        (None, Some(b)) => Ok(b),
        (None, None) => f.text.map(String::into_bytes),
    }
}

/// Tools > Sketch Tools > Sketch Picture.
pub fn start_picture(cad: &mut Cad) {
    if cad.sketch.is_none() {
        cad.set_status("Open a sketch first: the picture goes on its plane.");
        return;
    }
    platform::open(Pick::Picture);
}

/// Tools > Sketch Tools > Insert DXF.
pub fn start_dxf(cad: &mut Cad) {
    if cad.sketch.is_none() {
        cad.set_status("Open a sketch first, or open the DXF file as a new part (File > Open).");
        return;
    }
    platform::open(Pick::SketchDxf);
}

pub fn picture_opened(cad: &mut Cad, f: Opened) {
    let name = f.name.clone();
    let made = bytes_of(f).and_then(|b| crate::looks_ui::picture(&b));
    match made {
        Ok((image, ratio)) => add_picture(cad, &name, image, ratio),
        Err(e) => {
            cad.set_status(format!("{name}: {e}"));
            cad.notice = Some(crate::import_ui::Notice { title: "Sketch Picture".into(), text: format!("{name} could not be put on the sketch.\n\n{e}"), convert: None });
        }
    }
}

/// The picture, 100 mm wide, with its lower left corner on the origin.
pub fn add_picture(cad: &mut Cad, name: &str, image: Blob, ratio: f64) {
    if cad.active_sketch().is_none() {
        return;
    }
    let p = SketchPicture { name: name.to_string(), image, origin: DVec2::ZERO, width: 100.0, height: 100.0 / ratio.max(1e-6), angle_deg: 0.0, transparency: 0.0, flip: false };
    cad.checkpoint();
    if let Some(s) = cad.active_sketch_mut() {
        s.pictures.push(p);
        cad.picture_edit = Some(s.pictures.len() - 1);
    }
    cad.set_status(format!("{name} is on the sketch plane. Set its size and place in Sketch Picture."));
}

pub fn dxf_opened(cad: &mut Cad, f: Opened) {
    let name = f.name.clone();
    let read = bytes_of(f).and_then(|b| dxf::read(&b));
    let mut r = match read {
        Ok(r) => r,
        Err(e) => return cad.set_status(format!("{name}: {e}")),
    };
    if cad.active_sketch().is_none() {
        return;
    }
    // Its texts would be loose points here.
    for t in std::mem::take(&mut r.sketch.texts) {
        r.sketch.entities[t.anchor].deleted = true;
    }
    if r.texts > 0 {
        r.skipped.push(("texts".into(), r.texts));
    }
    let t = sketch_ops::Placement { center: DVec2::ZERO, angle: 0.0, scale: 1.0, shift: DVec2::ZERO };
    let mut made = vec![];
    crate::sketch_mode::run_op(cad, |s| {
        made = sketch_ops::insert_sketch(s, &r.sketch, &t);
        // What it says of being defined is about the sketch with them in it.
        s.solve();
        Ok(true)
    });
    // Selected, to be moved with Move Entities.
    cad.selection = made.iter().map(|e| Sel::SkEntity(*e)).collect();
    let mut t = format!("{name}: {} lines and curves inserted, selected", made.len());
    if !r.skipped.is_empty() {
        let l: Vec<String> = r.skipped.iter().map(|(k, n)| format!("{n} {}", k.to_lowercase())).collect();
        t += &format!(". Left out: {}", l.join(", "));
    }
    cad.set_status(t + ".");
}

/// The Sketch Picture PropertyManager, while a picture of the open sketch is edited.
pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(i) = cad.picture_edit else { return };
    let Some(count) = cad.active_sketch().map(|s| s.pictures.len()) else {
        cad.picture_edit = None;
        return;
    };
    if i >= count {
        cad.picture_edit = None;
        return;
    }
    let mut open = true;
    let mut gone = false;
    let mut ok = false;
    let mut pick = i;
    let names: Vec<String> = cad.active_sketch().map(|s| s.pictures.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
    let mut lock = cad.picture_lock;
    egui::Window::new("Sketch Picture").default_pos(egui::pos2(330.0, 160.0)).open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
        ui.set_width(300.0);
        if names.len() > 1 {
            egui::ComboBox::from_id_salt("picture_pick").width(300.0).selected_text(&names[i]).show_ui(ui, |ui| {
                for (k, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut pick, k, n);
                }
            });
        }
        let Some(p) = cad.active_sketch_mut().and_then(|s| s.pictures.get_mut(i)) else { return };
        ui.horizontal(|ui| {
            icon(ui, Icon::Decal);
            ui.label(egui::RichText::new(&p.name).weak());
        });
        ui.label(egui::RichText::new("Drag the picture to move it, a corner to size it.").weak().small());
        ui.add_space(4.0);
        ui.strong("Properties");
        let ratio = p.width / p.height.max(1e-9);
        let mut transparency = p.transparency * 100.0;
        egui::Grid::new("picture_props").num_columns(2).spacing([10.0, 6.0]).min_col_width(120.0).show(ui, |ui| {
            let num = |ui: &mut egui::Ui, ic: Icon, label: &str, v: &mut f64, speed: f64, unit: &str| {
                ui.horizontal(|ui| {
                    icon(ui, ic);
                    ui.label(label);
                });
                let r = ui.add_sized([110.0, 20.0], egui::DragValue::new(v).speed(speed).suffix(unit).max_decimals(3));
                ui.end_row();
                r
            };
            num(ui, Icon::Move, "Origin X", &mut p.origin.x, 0.5, " mm");
            num(ui, Icon::Move, "Origin Y", &mut p.origin.y, 0.5, " mm");
            num(ui, Icon::Rotate, "Angle", &mut p.angle_deg, 0.5, "°");
            if num(ui, Icon::Scale, "Width", &mut p.width, 0.5, " mm").changed() && lock {
                p.width = p.width.max(0.01);
                p.height = p.width / ratio;
            }
            if num(ui, Icon::Scale, "Height", &mut p.height, 0.5, " mm").changed() && lock {
                p.height = p.height.max(0.01);
                p.width = p.height * ratio;
            }
            ui.horizontal(|ui| {
                icon(ui, Icon::Eye);
                ui.label("Transparency");
            });
            ui.spacing_mut().slider_width = 62.0;
            ui.add(egui::Slider::new(&mut transparency, 0.0..=95.0).suffix(" %").fixed_decimals(0));
            ui.end_row();
        });
        p.transparency = transparency / 100.0;
        p.width = p.width.max(0.01);
        p.height = p.height.max(0.01);
        ui.add_space(4.0);
        ui.checkbox(&mut lock, "Lock aspect ratio");
        ui.checkbox(&mut p.flip, "Flip horizontal");
        ui.separator();
        ui.horizontal(|ui| {
            if labeled(ui, Icon::Cross, "Delete Picture").clicked() {
                gone = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if labeled(ui, Icon::Check, "OK").clicked() {
                    ok = true;
                }
            });
        });
    });
    cad.picture_lock = lock;
    if gone {
        cad.checkpoint();
        if let Some(s) = cad.active_sketch_mut() {
            s.pictures.remove(i);
        }
        cad.picture_edit = None;
        return;
    }
    cad.picture_edit = if ok || !open { None } else { Some(pick) };
    if ok || !open {
        cad.dirty_file = true;
    }
}

/// A picture being dragged: by a corner (its size) or inside (its place).
struct Drag {
    corner: Option<usize>,
    start: DVec2,
    was: SketchPicture,
}

static DRAG: std::sync::Mutex<Option<Drag>> = std::sync::Mutex::new(None);

/// While Sketch Picture is open, the left button drags the picture: inside
/// it moves it, a corner sizes it (the opposite corner stays). Returns the
/// handles to show, or None when no picture is being edited.
static HOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Was the cursor on the picture that is edited when last looked?
pub fn hot(cad: &Cad) -> bool {
    HOT.load(std::sync::atomic::Ordering::Relaxed) && cad.picture_edit.is_some() && cad.active_sketch().is_some()
}

pub fn drag_input(cad: &mut Cad, q: Option<DVec2>, px: f64, over: bool, buttons: &ButtonInput<MouseButton>, frame: mendy_document::Frame) -> Option<Vec<(mendy_document::DVec3, bool)>> {
    let i = cad.picture_edit?;
    let p = cad.active_sketch()?.pictures.get(i)?.clone();
    let mut drag = DRAG.lock().unwrap_or_else(|e| e.into_inner());
    if !buttons.pressed(MouseButton::Left) {
        *drag = None;
    }
    let corners = p.corners();
    let near = q.and_then(|q| (0..4).find(|&k| corners[k].distance(q) < px * 9.0));
    let rot = DVec2::from_angle(p.angle_deg.to_radians());
    let local = |q: DVec2, p: &SketchPicture| DVec2::from_angle(-p.angle_deg.to_radians()).rotate(q - p.origin);
    let inside = q.is_some_and(|q| {
        let l = local(q, &p);
        l.x >= 0.0 && l.y >= 0.0 && l.x <= p.width && l.y <= p.height
    });
    HOT.store(over && (near.is_some() || inside), std::sync::atomic::Ordering::Relaxed);
    if buttons.just_pressed(MouseButton::Left) && over && drag.is_none() {
        if let Some(q) = q.filter(|_| near.is_some() || inside) {
            cad.checkpoint();
            *drag = Some(Drag { corner: near, start: q, was: p.clone() });
        }
    }
    if let (Some(d), Some(q)) = (drag.as_ref(), q) {
        let w = &d.was;
        let mut n = w.clone();
        match d.corner {
            None => n.origin = w.origin + (q - d.start),
            Some(k) => {
                let size = DVec2::new(w.width, w.height);
                let box_of = |k: usize| DVec2::new(if k == 1 || k == 2 { size.x } else { 0.0 }, if k >= 2 { size.y } else { 0.0 });
                let a = box_of((k + 2) % 4);
                let c = local(q, w);
                let mut s = (c - a).abs().max(DVec2::splat(0.01));
                if cad.picture_lock {
                    let k = (s.x / size.x).max(s.y / size.y);
                    s = size * k;
                }
                let lo = DVec2::new(if c.x < a.x { a.x - s.x } else { a.x }, if c.y < a.y { a.y - s.y } else { a.y });
                n.origin = w.origin + rot.rotate(lo);
                n.width = s.x;
                n.height = s.y;
            }
        }
        if let Some(pic) = cad.active_sketch_mut().and_then(|s| s.pictures.get_mut(i)) {
            *pic = n;
        }
    }
    let hot = drag.as_ref().map_or(near, |d| d.corner);
    Some((0..4).map(|k| (frame.to_world(corners[k]), hot == Some(k))).collect())
}

/// The picture of a sketch under a point of its plane, the top one first.
pub fn picture_at(s: &mendy_document::sketch::Sketch, q: DVec2) -> Option<usize> {
    s.pictures.iter().enumerate().rev().find_map(|(k, p)| {
        let l = DVec2::from_angle(-p.angle_deg.to_radians()).rotate(q - p.origin);
        (l.x >= 0.0 && l.y >= 0.0 && l.x <= p.width && l.y <= p.height).then_some(k)
    })
}

/// A small picture before a label.
pub(crate) fn icon(ui: &mut egui::Ui, i: Icon) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
    crate::icons::paint(ui.painter(), r, i, true);
}

/// A button with a picture before its words.
pub(crate) fn labeled(ui: &mut egui::Ui, i: Icon, text: &str) -> egui::Response {
    let r = ui.add(egui::Button::new(format!("      {text}")).min_size(egui::vec2(0.0, 24.0)));
    let at = egui::Rect::from_center_size(egui::pos2(r.rect.left() + 14.0, r.rect.center().y), egui::vec2(16.0, 16.0));
    crate::icons::paint(ui.painter(), at, i, true);
    r
}

#[derive(Component)]
pub struct PictureMesh;

type Shown = Vec<([[f32; 3]; 4], SketchPicture)>;

/// The pictures of the sketches that are shown (and of the open one) on
/// their planes.
#[allow(clippy::too_many_arguments)]
pub fn show_pictures(cad: Res<Cad>, mut commands: Commands, mut last: Local<Option<Shown>>, old: Query<Entity, With<PictureMesh>>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut images: ResMut<Assets<Image>>, mut cache: Local<Vec<(Blob, Handle<Image>)>>) {
    let mut now: Shown = vec![];
    if !cad.in_assembly() && !cad.in_drawing && !cad.home {
        for f in &cad.doc.features[..cad.doc.active_len()] {
            let FeatureKind::Sketch { sketch, .. } = &f.kind else { continue };
            let editing = cad.sketch.as_ref().filter(|s| s.feature == f.id);
            if sketch.pictures.is_empty() || (editing.is_none() && !crate::extra_ui::sketch_shown(&cad, f.id)) {
                continue;
            }
            let Some(frame) = editing.map(|s| s.frame).or_else(|| cad.out.frames.get(&f.id).copied()) else { continue };
            for p in &sketch.pictures {
                now.push((p.corners().map(|c| frame.to_world(c).as_vec3().to_array()), p.clone()));
            }
        }
    }
    if last.as_ref() == Some(&now) {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    for (corners, p) in &now {
        let pic = match cache.iter().find(|c| c.0 == p.image) {
            Some(c) => c.1.clone(),
            None => {
                let Some((px, [w, h])) = p.image.unpack().ok().and_then(|b| crate::home::decode(&b)) else { continue };
                let h = images.add(crate::looks::image(w, h, px, 1, false));
                cache.push((p.image.clone(), h.clone()));
                h
            }
        };
        let a = Vec3::from(corners[0]);
        let n = (Vec3::from(corners[1]) - a).cross(Vec3::from(corners[3]) - a).normalize_or_zero();
        let (l, r) = if p.flip { (1.0, 0.0) } else { (0.0, 1.0) };
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, corners.to_vec());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![n.to_array(); 4]);
        // Pictures are stored from the top row down.
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[l, 1.0], [r, 1.0], [r, 0.0], [l, 0.0]]);
        mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
        let m = StandardMaterial { base_color: Color::srgba(1.0, 1.0, 1.0, 1.0 - p.transparency), base_color_texture: Some(pic), alpha_mode: AlphaMode::Blend, unlit: true, double_sided: true, cull_mode: None, depth_bias: 5.0, ..default() };
        // depth_bias: on a face of the model it would fight the face, and lose.
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.add(m)), Transform::IDENTITY, PictureMesh));
    }
    let used: Vec<Blob> = now.iter().map(|x| x.1.image.clone()).collect();
    cache.retain(|c| used.contains(&c.0));
    *last = Some(now);
}

/// Tools > Sketch Tools > Intersection Curve: sketch lines where the sketch
/// plane cuts the model, fixed where they are.
pub fn intersection_curve(cad: &mut Cad, kernel: &mendy_kernel::Kernel) {
    cad.intersect_now = false;
    let Some(frame) = cad.sketch.as_ref().map(|s| s.frame) else { return };
    let curves = match kernel.plane_curves(&frame) {
        Ok(c) => c,
        Err(e) => return cad.set_status(e),
    };
    let mut made = vec![];
    crate::sketch_mode::run_op(cad, |s| {
        for c in &curves {
            made.extend(add_fixed(s, c, &frame));
        }
        s.solve();
        Ok(true)
    });
    cad.selection = made.iter().map(|e| Sel::SkEntity(*e)).collect();
    cad.set_status(format!("Intersection Curve: {} lines and curves where the sketch plane cuts the model.", made.len()));
}

/// A curve of the model lying in the sketch plane, as fixed sketch geometry:
/// a line, arc or circle when it is one, else a spline through it.
fn add_fixed(s: &mut mendy_document::sketch::Sketch, pts: &[mendy_document::DVec3], frame: &mendy_document::Frame) -> Option<usize> {
    use mendy_document::sketch::EntityKind;
    use sketch_ops::Projected;
    let fixed = |s: &mut mendy_document::sketch::Sketch, q: DVec2| {
        let p = s.add_point(q);
        s.points[p].fixed = true;
        p
    };
    let kind = match sketch_ops::project_edge(pts, frame) {
        Ok(Projected::Line(a, b)) => EntityKind::Line { a: fixed(s, a), b: fixed(s, b) },
        Ok(Projected::Circle(c, r)) => EntityKind::Circle { center: fixed(s, c), radius: r },
        Ok(Projected::Arc(c, a, b)) => EntityKind::Arc { center: fixed(s, c), start: fixed(s, a), end: fixed(s, b) },
        Ok(Projected::Spline(..)) | Err(_) => {
            let q: Vec<DVec2> = pts.iter().map(|p| frame.to_local(*p)).collect();
            if q.len() < 2 {
                return None;
            }
            let closed = q[0].distance(q[q.len() - 1]) < 1e-6;
            let step = (q.len() / 24).max(1);
            let mut keep: Vec<DVec2> = q.iter().step_by(step).copied().collect();
            if closed {
                keep.pop();
            } else if keep.last() != q.last() {
                keep.push(q[q.len() - 1]);
            }
            let ids = keep.into_iter().map(|p| fixed(s, p)).collect();
            return Some(s.add_spline(ids, closed, false));
        }
    };
    Some(s.add_entity(kind, false))
}

/// Save Sketch as DXF: the open sketch, or the one selected.
pub fn save_sketch_dxf(cad: &mut Cad) {
    let id = cad.sketch.as_ref().map(|s| s.feature).or_else(|| cad.selection.iter().find_map(|s| if let Sel::Feature(f) = s { Some(*f) } else { None }));
    let Some((name, sketch)) = id.and_then(|id| cad.doc.get(id)).and_then(|f| match &f.kind {
        FeatureKind::Sketch { sketch, .. } => Some((f.name.clone(), sketch.clone())),
        _ => None,
    }) else {
        return cad.set_status("Open a sketch, or select one in the FeatureManager.");
    };
    let text = dxf::write(&sketch);
    let file = format!("{}_{}.dxf", cad.doc.name, name);
    if platform::WEB {
        platform::download(&file, text.as_bytes());
        return cad.set_status(format!("Downloaded {file}"));
    }
    let Some(p) = platform::save_path("DXF", "dxf", &file) else { return };
    match crate::platform::write_atomic(&p, text) {
        Ok(()) => cad.set_status(format!("Saved {}", p.display())),
        Err(e) => cad.set_status(format!("Not saved: {e}")),
    }
}
