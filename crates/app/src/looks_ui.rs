//! The DisplayManager: appearances, decals and the scene.

use bevy_egui::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, TextureHandle, TextureOptions, pos2, vec2};
use mendy_document::DVec3;
use mendy_document::import::Blob;
use mendy_document::looks::*;

use crate::icons::{Icon, icon_button};
use crate::looks;
use crate::state::{Cad, Sel};
use crate::ui::{group_opt, num_field, tree_row};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Appearances,
    Decals,
    Scene,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Part,
    Body,
    Feature,
    Face,
}

impl Level {
    /// As SolidWorks lists them, with their icons.
    pub const ALL: [(Level, Icon, &'static str); 4] = [(Level::Part, Icon::Part, "Part"), (Level::Body, Icon::Body, "Body"), (Level::Feature, Icon::PickFeature, "Feature"), (Level::Face, Icon::PickFace, "Face")];
}

/// What an edit may change, as it was before.
#[derive(Clone, Debug, PartialEq)]
pub struct Before {
    look: Option<Appearance>,
    paints: Vec<Paint>,
    decals: Vec<Decal>,
    color: [f32; 3],
}

/// Appearance or decal that is being edited, until OK.
#[derive(Clone, Debug)]
pub enum Edit {
    Look { level: Level, a: Appearance, group: usize, before: Before },
    Decal { id: u32, before: Before },
}

fn state(cad: &Cad) -> Before {
    Before { look: cad.doc.look.clone(), paints: cad.doc.paints.clone(), decals: cad.doc.decals.clone(), color: cad.doc.color }
}

fn restore(cad: &mut Cad, b: &Before) {
    (cad.doc.look, cad.doc.paints, cad.doc.decals, cad.doc.color) = (b.look.clone(), b.paints.clone(), b.decals.clone(), b.color);
}

fn can_edit(cad: &mut Cad) -> bool {
    if cad.in_assembly() {
        cad.set_status("An assembly has the appearances of its parts. Open the part to change them.");
        return false;
    }
    if cad.sketch.is_some() || cad.pm.is_some() {
        cad.set_status("Finish the sketch or the command first.");
        return false;
    }
    true
}

pub fn start_look(cad: &mut Cad, level: Level) {
    if !can_edit(cad) {
        return;
    }
    cancel(cad);
    // Begin with what it is now.
    let at = cad.selection.iter().find_map(|s| match s {
        Sel::Face(f) => Some(*f),
        Sel::Body(b) => cad.out.faces.iter().position(|f| f.solid == *b),
        Sel::Feature(id) => cad.out.made.get(id).and_then(|m| m.first().copied()),
        _ => None,
    });
    let now = at.filter(|_| level != Level::Part).and_then(|f| cad.looks.of(f).cloned()).or_else(|| cad.doc.look.clone());
    let a = Appearance { color: if level == Level::Part { cad.doc.color } else { now.as_ref().map_or(cad.doc.color, |a| a.color) }, ..now.unwrap_or_else(|| looks::plain(cad.doc.color)) };
    cad.look_edit = Some(Box::new(Edit::Look { level, a, group: 0, before: state(cad) }));
    cad.show_display = true;
}

/// Put the appearance on everything it is for.
pub fn apply(cad: &mut Cad) {
    let Some(Edit::Look { level, a, before, .. }) = cad.look_edit.as_deref().cloned() else { return };
    restore(cad, &before);
    let a = a.sound();
    let targets: Vec<Target> = match level {
        Level::Part => {
            cad.doc.color = a.color;
            cad.doc.look = Some(a);
            return;
        }
        Level::Face => cad.selection.iter().filter_map(|s| if let Sel::Face(f) = s { Some(Target::Face(cad.out.faces.get(*f)?.face_ref())) } else { None }).collect(),
        Level::Body => {
            let mut b: Vec<usize> = cad.selection.iter().filter_map(|s| cad.body_of(s)).collect();
            b.sort_unstable();
            b.dedup();
            b.into_iter().filter_map(|b| crate::looks::body_target(&cad.out, b)).collect()
        }
        Level::Feature => chosen_features(cad).into_iter().map(Target::Feature).collect(),
    };
    for on in targets {
        paint(cad, on, a.clone());
    }
}

/// The features picked for an appearance: those clicked in the tree, and
/// those that made the faces clicked.
fn chosen_features(cad: &Cad) -> Vec<mendy_document::FeatureId> {
    let mut ids = vec![];
    for s in &cad.selection {
        let id = match s {
            Sel::Feature(id) => cad.doc.features.iter().find(|f| f.id == *id).filter(|f| !matches!(f.kind, mendy_document::FeatureKind::Sketch { .. })).map(|f| f.id),
            Sel::Face(f) => cad.face_owner.1.get(f).copied().flatten(),
            _ => None,
        };
        if let Some(id) = id.filter(|id| !ids.contains(id)) {
            ids.push(id);
        }
    }
    ids
}

/// The features that made the faces an appearance may go on: the one
/// dropped on, or those selected while Feature is chosen. Found with the
/// kernel, once for each face until the model changes.
pub fn find_owners(cad: &mut Cad, kernel: &mendy_kernel::Kernel) {
    let feature = matches!(cad.look_edit.as_deref(), Some(Edit::Look { level: Level::Feature, .. }));
    let mut want: Vec<usize> = cad.look_drop.as_ref().map(|d| d.face).into_iter().collect();
    if feature {
        want.extend(cad.selection.iter().filter_map(|s| if let Sel::Face(f) = s { Some(*f) } else { None }));
    }
    if want.is_empty() {
        return;
    }
    if cad.face_owner.0 != cad.out_version {
        cad.face_owner = (cad.out_version, Default::default());
    }
    for f in want {
        if !cad.face_owner.1.contains_key(&f) {
            let id = cad.out.faces.get(f).and_then(|x| kernel.feature_of_face(&cad.doc, x));
            cad.face_owner.1.insert(f, id);
        }
    }
}

fn feature_name(cad: &Cad, id: mendy_document::FeatureId) -> Option<String> {
    cad.doc.features.iter().find(|f| f.id == id).map(|f| f.name.clone())
}

/// Instead of what was there.
pub fn paint(cad: &mut Cad, on: Target, look: Appearance) {
    let same = |t: &Target| match (t, &on) {
        (Target::Face(a), Target::Face(b)) => crate::scene::find_face(cad, a) == crate::scene::find_face(cad, b),
        (Target::Body(a), Target::Body(b)) => crate::looks::body_for(&cad.out, a) == crate::looks::body_for(&cad.out, b),
        (Target::Feature(a), Target::Feature(b)) => a == b,
        _ => false,
    };
    let keep: Vec<bool> = cad.doc.paints.iter().map(|p| !same(&p.on)).collect();
    let mut i = 0;
    cad.doc.paints.retain(|_| {
        i += 1;
        keep[i - 1]
    });
    cad.doc.paints.push(Paint { on, look });
}

/// As `paint`, in a part that is not the one in front (in an assembly).
pub fn paint_doc(doc: &mut mendy_document::Document, out: &mendy_kernel::BuildOutput, on: Target, look: Appearance) {
    let same = |t: &Target| match (t, &on) {
        (Target::Face(a), Target::Face(b)) => looks::face_for(out, a).is_some_and(|f| Some(f) == looks::face_for(out, b)),
        (Target::Body(a), Target::Body(b)) => looks::body_for(out, a).is_some_and(|x| Some(x) == looks::body_for(out, b)),
        (Target::Feature(a), Target::Feature(b)) => a == b,
        _ => false,
    };
    doc.paints.retain(|p| !same(&p.on));
    doc.paints.push(Paint { on, look });
}

// ---------------------------------------------------------------------
// Dragging from the library onto the model
// ---------------------------------------------------------------------

/// An appearance dropped on the model, waiting for Face, Feature, Body or Part.
#[derive(Clone, Debug)]
pub struct Dropped {
    pub look: Appearance,
    pub face: usize,
    pub at: egui::Pos2,
}

/// Follows an appearance dragged from the library, and asks where it goes
/// when it is dropped on the model, as SolidWorks does.
pub fn drag_drop(ctx: &egui::Context, cad: &mut Cad, vi: &crate::view::ViewInfo) {
    if let Some(a) = cad.look_drag.clone() {
        let p = ctx.pointer_latest_pos();
        let at = |p: egui::Pos2| bevy::math::Vec2::new(p.x, p.y);
        let face = p.filter(|p| !cad.in_drawing && vi.viewport.contains(at(*p))).and_then(|p| crate::view::pick_face(cad, vi, at(p))).map(|f| f.0);
        cad.hover = face.map(Sel::Face);
        if let Some(p) = p {
            egui::Area::new("look_drag".into()).fixed_pos(p - vec2(16.0, 16.0)).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                draw_ball(ui, r, &a);
            });
        }
        ctx.set_cursor_icon(if face.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::NoDrop });
        if !ctx.input(|i| i.pointer.primary_down()) {
            cad.look_drag = None;
            cad.hover = None;
            if let (Some(face), Some(at)) = (face, p) {
                if cad.sketch.is_some() || cad.pm.is_some() {
                    cad.set_status("Finish the sketch or the command first.");
                } else {
                    cancel(cad);
                    cad.selection = vec![Sel::Face(face)];
                    cad.look_drop = Some(Dropped { look: a, face, at });
                }
            }
        }
        return;
    }
    let Some(d) = cad.look_drop.clone() else { return };
    let assembly = cad.in_assembly();
    let Some(f) = cad.out.faces.get(d.face) else {
        cad.look_drop = None;
        return;
    };
    let part = if assembly { crate::assembly::comp_name_at(cad, d.face).unwrap_or_default() } else { cad.doc.name.clone() };
    let body = if assembly { "Body".to_string() } else { cad.body_name(f.solid) };
    let mut pick = None;
    let r = egui::Area::new("look_drop".into()).fixed_pos(d.at + vec2(10.0, 10.0)).order(egui::Order::Foreground).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(190.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                draw_ball(ui, r, &d.look);
                ui.label(RichText::new(&d.look.name).strong());
            });
            ui.label(RichText::new("Apply to:").weak());
            // The feature, once the kernel has found it (not in an assembly,
            // whose parts are built elsewhere).
            let feature = if assembly { None } else { cad.face_owner.1.get(&d.face).copied().flatten().filter(|_| cad.face_owner.0 == cad.out_version).and_then(|id| feature_name(cad, id)) };
            let rows = [(Level::Face, Icon::PickFace, Some(format!("Face<{}>", d.face + 1))), (Level::Feature, Icon::PickFeature, feature), (Level::Body, Icon::Body, Some(body)), (Level::Part, if assembly { Icon::Assembly } else { Icon::Part }, Some(part))];
            for (l, icon, t) in rows {
                if let Some(t) = t
                    && drop_row(ui, icon, &t).clicked()
                {
                    pick = Some(l);
                }
            }
            if assembly {
                ui.label(RichText::new("It goes into the part; saving the assembly saves the part.").weak().small());
            }
        });
    });
    if let Some(l) = pick {
        cad.look_drop = None;
        dropped_on(cad, &d, l);
        cad.hover = None;
    } else if r.response.clicked_elsewhere() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cad.look_drop = None;
        cad.selection.clear();
    } else {
        cad.hover = Some(Sel::Face(d.face));
    }
}

/// A choice of the menu after a drop: an icon and text.
fn drop_row(ui: &mut egui::Ui, icon: Icon, text: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(180.0), 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 2.0, Color32::from_rgb(229, 241, 251));
    }
    let i = egui::Rect::from_center_size(pos2(r.left() + 13.0, r.center().y), vec2(16.0, 16.0));
    crate::icons::paint(ui.painter(), i, icon, true);
    ui.painter_at(r).text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.5), Color32::from_rgb(25, 28, 34));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn dropped_on(cad: &mut Cad, d: &Dropped, level: Level) {
    let a = d.look.clone().sound();
    cad.selection.clear();
    if cad.in_assembly() {
        match crate::assembly::paint_part(cad, d.face, level, a) {
            Ok(name) => cad.set_status(format!("{} put on {name}. Save the assembly to keep it in the part.", d.look.name)),
            Err(e) => cad.set_status(e),
        }
        return;
    }
    if !can_edit(cad) {
        return;
    }
    let Some(f) = cad.out.faces.get(d.face) else { return };
    let target = match level {
        Level::Part => None,
        Level::Face => Some(Target::Face(f.face_ref())),
        Level::Body => looks::body_target(&cad.out, f.solid),
        Level::Feature => match cad.face_owner.1.get(&d.face).copied().flatten() {
            Some(id) => Some(Target::Feature(id)),
            None => return cad.set_status("The feature of that face is not found."),
        },
    };
    cad.checkpoint();
    match target {
        Some(t) => paint(cad, t, a),
        None => {
            cad.doc.color = a.color;
            cad.doc.look = Some(a);
        }
    }
}

pub fn cancel(cad: &mut Cad) {
    if let Some(e) = cad.look_edit.take() {
        match &*e {
            Edit::Look { before, .. } | Edit::Decal { before, .. } => restore(cad, before),
        }
    }
}

pub fn finish(cad: &mut Cad) {
    let Some(e) = cad.look_edit.take() else { return };
    let (Edit::Look { before, .. } | Edit::Decal { before, .. }) = &*e;
    let after = state(cad);
    if after != *before {
        // One step to undo.
        restore(cad, before);
        cad.checkpoint();
        restore(cad, &after);
    }
    cad.selection.clear();
}

// ---------------------------------------------------------------------
// Decals
// ---------------------------------------------------------------------

/// A picture file as PNG, not larger than it needs to be.
/// The kinds of picture that can be put on a sketch, a face or the background.
pub const PICTURE_EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp", "tif", "tiff", "PNG", "JPG", "JPEG", "BMP", "TIF", "TIFF"];

/// What kind of picture the bytes are, by how they begin.
fn picture_kind(bytes: &[u8]) -> Result<&'static str, String> {
    let other = |kind: &str| Err(format!("{kind} pictures cannot be used yet. Save it as PNG or JPEG (in Paint, GIMP or any picture viewer: Save As) and pick that."));
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Ok("image/png"),
        [0xff, 0xd8, 0xff, ..] => Ok("image/jpeg"),
        [b'B', b'M', ..] => Ok("image/bmp"),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => Ok("image/tiff"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => other("WebP"),
        [b'G', b'I', b'F', b'8', ..] => other("GIF"),
        [_, _, _, _, b'f', b't', b'y', b'p', b'h', b'e', b'i', ..] | [_, _, _, _, b'f', b't', b'y', b'p', b'm', b'i', b'f', ..] => other("HEIC"),
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', ..] => other("AVIF"),
        [b'<', ..] | [0xef, 0xbb, 0xbf, b'<', ..] => other("SVG"),
        [] => Err("The file is empty.".into()),
        _ => Err("This is not a picture that can be read. PNG, JPEG, BMP and TIFF can be used.".into()),
    }
}

pub fn picture(bytes: &[u8]) -> Result<(Blob, f64), String> {
    picture_upto(bytes, 1024)
}

/// The same with at most so many pixels to a side.
pub fn picture_upto(bytes: &[u8], most: usize) -> Result<(Blob, f64), String> {
    use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
    let mime = picture_kind(bytes)?;
    let img = Image::from_buffer(bytes, ImageType::MimeType(mime), CompressedImageFormats::NONE, true, ImageSampler::Default, bevy::asset::RenderAssetUsages::MAIN_WORLD).map_err(|e| format!("This picture cannot be read ({e}). Save it again as PNG and pick that."))?;
    // Every kind as 8-bit RGBA, whatever it was (gray, 16-bit, without alpha).
    let img = if img.texture_descriptor.format == bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb { img } else { img.convert(bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb).ok_or("This picture has colors in a form that cannot be used (such as 16 bits each). Save it again as an 8-bit PNG or a JPEG.")? };
    let (w, h) = (img.width() as usize, img.height() as usize);
    let data = img.data.filter(|d| d.len() == w * h * 4 && w * h > 0).ok_or("This picture is empty or cannot be read. Save it again as PNG and pick that.")?;
    let k = (w.max(h) as f64 / most as f64).max(1.0);
    let (nw, nh) = (((w as f64 / k) as usize).max(1), ((h as f64 / k) as usize).max(1));
    let mut px = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let r = |a: usize, m: usize| (a as f64 * k) as usize..(((a + 1) as f64 * k) as usize).clamp((a as f64 * k) as usize + 1, m);
            let (mut s, mut n) = ([0f64; 4], 0.0);
            for v in r(y, h) {
                for u in r(x, w) {
                    let p = &data[(v * w + u) * 4..][..4];
                    let a = p[3] as f64;
                    (0..3).for_each(|c| s[c] += p[c] as f64 * a);
                    s[3] += a;
                    n += 1.0;
                }
            }
            let a = s[3].max(1e-9);
            px.extend([s[0] / a, s[1] / a, s[2] / a, s[3] / n].map(|v| v.round().clamp(0.0, 255.0) as u8));
        }
    }
    Ok((Blob::pack(&mendy_document::import::png(nw, nh, &px)), nw as f64 / nh as f64))
}

pub fn add_decal(cad: &mut Cad, name: &str, bytes: &[u8], face: usize, at: DVec3) -> Result<u32, String> {
    let (image, ratio) = picture(bytes)?;
    let f = cad.out.faces.get(face).ok_or("Select a face for the decal.")?;
    let face_ref = f.face_ref();
    // A third of the face, as a start.
    let size = f.area.sqrt() * 0.4;
    let (width, height) = if ratio >= 1.0 { (size, size / ratio) } else { (size * ratio, size) };
    let id = cad.doc.decals.iter().map(|d| d.id).max().unwrap_or(0) + 1;
    cad.doc.decals.push(Decal { id, name: name.to_string(), image, face: face_ref, at, width, height, angle: 0.0, flip: false, opacity: 1.0 });
    Ok(id)
}

/// Where on a face a decal begins.
fn middle(cad: &Cad, face: usize) -> Option<DVec3> {
    let f = cad.out.faces.get(face)?;
    match (f.planar, f.axis, f.radius) {
        (false, Some((o, d)), Some(r)) => {
            let d = d.normalize_or(DVec3::Z);
            let c = o + d * d.dot(f.center - o);
            let out = (DVec3::Z - d * d.z).try_normalize().unwrap_or(DVec3::X);
            Some(c + out * r)
        }
        _ => Some(f.center),
    }
}

pub fn new_decal(cad: &mut Cad, face: Option<usize>, at: Option<DVec3>) {
    if !can_edit(cad) {
        return;
    }
    let Some(face) = face.or_else(|| cad.selection.iter().find_map(|s| if let Sel::Face(f) = s { Some(*f) } else { None })) else {
        cad.set_status("Select a face first, then add the decal.");
        return;
    };
    let Some(at) = at.or_else(|| middle(cad, face)) else { return };
    let Some((name, bytes)) = pick_picture() else { return };
    cancel(cad);
    let before = state(cad);
    match bytes.and_then(|b| add_decal(cad, &name, &b, face, at)) {
        Ok(id) => {
            cad.selection = vec![Sel::Face(face)];
            cad.look_edit = Some(Box::new(Edit::Decal { id, before }));
            cad.show_display = true;
            cad.display_tab = Tab::Decals;
        }
        Err(e) => {
            cad.set_status(e.clone());
            cad.notice = Some(crate::import_ui::Notice { title: "Decal".into(), text: format!("{name} could not be used as a decal.\n\n{e}"), convert: None });
        }
    }
}

fn pick_picture() -> Option<(String, Result<Vec<u8>, String>)> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let p = rfd::FileDialog::new().add_filter("Pictures", PICTURE_EXTS).pick_file()?;
        let name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Some((name, std::fs::read(&p).map_err(|e| e.to_string())))
    }
    #[cfg(target_arch = "wasm32")]
    None
}

/// A face was clicked while something is edited: the decal goes there.
pub fn clicked(cad: &mut Cad, face: usize, at: DVec3) {
    let Some(Edit::Decal { id, .. }) = cad.look_edit.as_deref() else { return };
    let id = *id;
    let Some(r) = cad.out.faces.get(face).map(|f| f.face_ref()) else { return };
    if let Some(d) = cad.doc.decals.iter_mut().find(|d| d.id == id) {
        (d.face, d.at) = (r, at);
    }
    cad.selection = vec![Sel::Face(face)];
}

// ---------------------------------------------------------------------
// The panel
// ---------------------------------------------------------------------

fn texture(ctx: &egui::Context, a: &Appearance) -> TextureHandle {
    let id = egui::Id::new(("ball", format!("{a:?}")));
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return t;
    }
    let n = 48;
    let t = ctx.load_texture("ball", egui::ColorImage::from_rgba_unmultiplied([n, n], &looks::ball(a, n)), TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

fn draw_ball(ui: &egui::Ui, r: egui::Rect, a: &Appearance) {
    let t = texture(ui.ctx(), a);
    ui.painter().image(t.id(), r, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

pub fn panel(ui: &mut egui::Ui, cad: &mut Cad) {
    if cad.look_edit.is_some() {
        edit_panel(ui, cad);
        return;
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        for (t, n) in [(Tab::Appearances, "Appearances"), (Tab::Decals, "Decals"), (Tab::Scene, "Scene")] {
            ui.selectable_value(&mut cad.display_tab, t, n);
        }
    });
    ui.separator();
    ui.spacing_mut().item_spacing.y = 2.0;
    match cad.display_tab {
        Tab::Appearances => appearances(ui, cad),
        Tab::Decals => decals(ui, cad),
        Tab::Scene => scene_panel(ui, cad),
    }
}

fn row(ui: &mut egui::Ui, a: &Appearance, text: &str, indent: f32, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    if on || resp.hovered() {
        ui.painter().rect_filled(r, 0.0, if on { Color32::from_rgb(204, 228, 247) } else { Color32::from_rgb(229, 241, 251) });
    }
    draw_ball(ui, egui::Rect::from_center_size(pos2(r.left() + indent + 14.0, r.center().y), vec2(20.0, 20.0)), a);
    ui.painter_at(r).text(pos2(r.left() + indent + 30.0, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.5), Color32::from_rgb(25, 28, 34));
    resp
}

fn big_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.add(egui::Button::new(text).min_size(vec2((ui.available_width() - 8.0).max(60.0), 26.0))).clicked()
    }).inner
}

fn appearances(ui: &mut egui::Ui, cad: &mut Cad) {
    if cad.in_assembly() {
        ui.label(RichText::new("  The parts have their own appearances.").weak());
        library_panel(ui, cad);
        return;
    }
    let mut todo: Option<(Option<usize>, bool)> = None;
    let base = Appearance { color: cad.doc.color, ..cad.doc.look.clone().unwrap_or_else(|| looks::plain(cad.doc.color)) };
    let r = row(ui, &base, &format!("{}  ({})", base.name, cad.doc.name), 4.0, false);
    if r.double_clicked() {
        todo = Some((None, false));
    }
    r.context_menu(|ui| {
        if crate::icons::menu_item(ui, "Edit Appearance").clicked() {
            todo = Some((None, false));
            ui.close();
        }
        if crate::icons::menu_item(ui, "Remove Appearance").clicked() {
            todo = Some((None, true));
            ui.close();
        }
    });
    for i in 0..cad.doc.paints.len() {
        let p = cad.doc.paints[i].clone();
        let (what, sel) = match &p.on {
            Target::Face(r) => match crate::scene::find_face(cad, r) {
                Some(f) => (format!("Face<{}>", f + 1), Some(Sel::Face(f))),
                None => ("missing face".into(), None),
            },
            Target::Body(m) => match crate::looks::body_for(&cad.out, m) {
                Some(b) => (cad.body_name(b), Some(Sel::Body(b))),
                None => ("missing body".into(), None),
            },
            Target::Feature(id) => match feature_name(cad, *id) {
                Some(n) => (n, Some(Sel::Feature(*id))),
                None => ("missing feature".into(), None),
            },
        };
        let r = row(ui, &p.look, &format!("{}  ({what})", p.look.name), 18.0, sel.is_some_and(|s| cad.is_selected(s)));
        if r.clicked() {
            cad.selection = sel.into_iter().collect();
        }
        if r.double_clicked() {
            todo = Some((Some(i), false));
        }
        r.context_menu(|ui| {
            if crate::icons::menu_item(ui, "Edit Appearance").clicked() {
                todo = Some((Some(i), false));
                ui.close();
            }
            if crate::icons::menu_item(ui, "Remove Appearance").clicked() {
                todo = Some((Some(i), true));
                ui.close();
            }
        });
    }
    match todo {
        Some((None, true)) => {
            cad.checkpoint();
            cad.doc.look = None;
            cad.doc.color = crate::prefs::get().part;
        }
        Some((Some(i), true)) => {
            cad.checkpoint();
            cad.doc.paints.remove(i);
        }
        Some((None, false)) => start_look(cad, Level::Part),
        Some((Some(i), false)) => {
            let (sel, level) = match &cad.doc.paints[i].on {
                Target::Face(r) => (crate::scene::find_face(cad, r).map(Sel::Face), Level::Face),
                Target::Body(m) => (crate::looks::body_for(&cad.out, m).map(Sel::Body), Level::Body),
                Target::Feature(id) => (Some(Sel::Feature(*id)), Level::Feature),
            };
            cad.selection = sel.into_iter().collect();
            start_look(cad, level);
        }
        None => {}
    }
    if big_button(ui, "Add Appearance...") {
        start_look(cad, selected_level(cad));
    }
    if !cad.doc.paints.is_empty() && big_button(ui, "Remove from Faces, Features and Bodies") {
        cad.checkpoint();
        cad.doc.paints.clear();
    }
    library_panel(ui, cad);
}

/// The balls of a group of the library: the one clicked, and the one that
/// began to be dragged (when `drag`).
fn library_grid(ui: &mut egui::Ui, group: &mut usize, chosen: &str, drag: bool) -> (Option<Appearance>, Option<Appearance>) {
    let lib = library();
    *group = (*group).min(lib.len() - 1);
    egui::ComboBox::from_id_salt(("look_group", drag)).width(ui.available_width() - 8.0).selected_text(lib[*group].0).show_ui(ui, |ui| {
        for (i, g) in lib.iter().enumerate() {
            ui.selectable_value(group, i, g.0);
        }
    });
    ui.add_space(3.0);
    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
    let (mut click, mut dragged) = (None, None);
    ui.horizontal_wrapped(|ui| {
        for x in &lib[*group].1 {
            let (r, resp) = ui.allocate_exact_size(vec2(50.0, 50.0), if drag { Sense::click_and_drag() } else { Sense::click() });
            let on = chosen == x.name;
            if on || resp.hovered() {
                ui.painter().rect(r, 3.0, if on { Color32::from_rgb(204, 228, 247) } else { Color32::from_rgb(232, 242, 251) }, Stroke::new(1.0, Color32::from_rgb(140, 180, 220)), egui::StrokeKind::Inside);
            }
            draw_ball(ui, r.shrink(4.0), x);
            if drag && resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if resp.drag_started() {
                dragged = Some(x.clone());
            }
            if resp.on_hover_text(&x.name).clicked() {
                click = Some(x.clone());
            }
        }
    });
    (click, dragged)
}

/// The library under what is applied: drag onto the model, or click.
fn library_panel(ui: &mut egui::Ui, cad: &mut Cad) {
    ui.add_space(6.0);
    group_opt(ui, "Appearance Library", |ui| {
        ui.label(RichText::new("Drag one onto a face of the model, then choose Face, Feature, Body or Part.").weak());
        let id = egui::Id::new("library_group");
        let mut group = ui.ctx().data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
        let (click, drag) = library_grid(ui, &mut group, "", true);
        ui.ctx().data_mut(|d| d.insert_temp(id, group));
        if let Some(x) = drag {
            cad.look_drop = None;
            cad.look_drag = Some(x);
        } else if let Some(x) = click {
            if cad.in_assembly() {
                cad.set_status("Drag it onto a face of a part.");
                return;
            }
            // With what is selected, as Edit Appearance.
            start_look(cad, selected_level(cad));
            if let Some(Edit::Look { a, .. }) = cad.look_edit.as_deref_mut() {
                *a = x;
                apply(cad);
            }
        }
    });
}

pub fn selected_level(cad: &Cad) -> Level {
    if cad.selection.iter().any(|s| matches!(s, Sel::Face(_))) {
        Level::Face
    } else if cad.selection.iter().any(|s| matches!(s, Sel::Feature(_))) {
        Level::Feature
    } else if cad.selection.iter().any(|s| matches!(s, Sel::Body(_))) {
        Level::Body
    } else {
        Level::Part
    }
}

fn decals(ui: &mut egui::Ui, cad: &mut Cad) {
    if cad.in_assembly() {
        ui.label(RichText::new("The parts have their own decals.").weak());
        return;
    }
    let mut todo = None;
    for d in cad.doc.decals.clone() {
        let r = tree_row(ui, Icon::Decal, &d.name, 8.0, false, false, d.opacity <= 0.0, false);
        if r.double_clicked() {
            todo = Some((d.id, false));
        }
        r.context_menu(|ui| {
            if crate::icons::menu_item(ui, "Edit Decal").clicked() {
                todo = Some((d.id, false));
                ui.close();
            }
            if crate::icons::menu_item(ui, "Delete").clicked() {
                todo = Some((d.id, true));
                ui.close();
            }
        });
    }
    if cad.doc.decals.is_empty() {
        ui.label(RichText::new("  No decals").weak());
    }
    match todo {
        Some((id, true)) => {
            cad.checkpoint();
            cad.doc.decals.retain(|d| d.id != id);
        }
        Some((id, false)) if can_edit(cad) => {
            let before = state(cad);
            cad.look_edit = Some(Box::new(Edit::Decal { id, before }));
        }
        _ => {}
    }
    if big_button(ui, "Add Decal...") {
        new_decal(cad, None, None);
    }
    ui.label(RichText::new("  Select a face, then add a picture to it.").weak());
}

fn scene_panel(ui: &mut egui::Ui, cad: &mut Cad) {
    let now = looks::scene_of(cad);
    let mut s = now.clone();
    for (g, list) in scenes() {
        group_opt(ui, g, |ui| {
            for x in list {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                let on = now.name == x.name;
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 2.0, if on { Color32::from_rgb(204, 228, 247) } else { Color32::from_rgb(229, 241, 251) });
                }
                swatch(ui, egui::Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(38.0, 22.0)), &x);
                ui.painter_at(r).text(pos2(r.left() + 50.0, r.center().y), Align2::LEFT_CENTER, &x.name, FontId::proportional(12.5), Color32::from_rgb(25, 28, 34));
                if resp.clicked() {
                    s = x;
                }
            }
        });
    }
    group_opt(ui, "Edit Scene", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (b, t) in [(Backdrop::User, "Preferences"), (Backdrop::Plain, "Plain"), (Backdrop::Gradient, "Gradient")] {
                ui.radio_value(&mut s.back, b, t);
            }
            if s.image.is_some() {
                ui.radio_value(&mut s.back, Backdrop::Image, "Image");
            }
        });
        let color = |ui: &mut egui::Ui, t: &str, c: &mut [f32; 3]| {
            ui.horizontal(|ui| {
                let mut b = c.map(|v| (v * 255.0).round() as u8);
                let r = ui.color_edit_button_srgb(&mut b);
                if r.changed() {
                    *c = b.map(|v| f32::from(v) / 255.0);
                }
                crate::theme::swatch(ui, &r, egui::Color32::from_rgb(b[0], b[1], b[2]));
                ui.label(t);
            });
        };
        if matches!(s.back, Backdrop::Plain | Backdrop::Gradient) {
            color(ui, if s.back == Backdrop::Plain { "Background" } else { "Top gradient color" }, &mut s.top);
        }
        if s.back == Backdrop::Gradient {
            color(ui, "Bottom gradient color", &mut s.bottom);
        }
        if !crate::platform::WEB && ui.button("Background image...").clicked() {
            match pick_picture().map(|(_, b)| b.and_then(|b| picture(&b))) {
                Some(Ok((p, _))) => (s.image, s.back) = (Some(p), Backdrop::Image),
                Some(Err(e)) => {
                    cad.set_status(e.clone());
                    cad.notice = Some(crate::import_ui::Notice { title: "Background image".into(), text: e, convert: None });
                }
                None => {}
            }
        }
        ui.checkbox(&mut s.floor_shadow, "Floor shadow");
        slider(ui, "Ambient light", &mut s.ambient, 0.0..=2.5);
        slider(ui, "Directional light", &mut s.sun, 0.0..=2.5);
    });
    if s != now {
        // A slider or a color that is being dragged is one step.
        if ui.input(|i| i.pointer.any_down()) && s.name == now.name {
            let assembly = cad.in_assembly();
            if cad.scene_drag.is_none() {
                cad.checkpoint();
                cad.scene_drag = Some(());
            }
            match &mut cad.asm {
                Some(a) if assembly => a.a.scene = Some(s),
                _ => cad.doc.scene = Some(s),
            }
            cad.dirty_file = true;
        } else {
            looks::set_scene(cad, s);
        }
    }
    if !ui.input(|i| i.pointer.any_down()) {
        cad.scene_drag = None;
    }
}

/// A scene in a menu: its background, as small as an icon.
fn scene_swatch(painter: &egui::Painter, r: egui::Rect, s: &Scene) {
    backdrop(painter, r, s);
    painter.rect_stroke(r, 1.0, Stroke::new(1.0, Color32::from_rgb(120, 128, 142)), egui::StrokeKind::Inside);
}

fn backdrop(painter: &egui::Painter, r: egui::Rect, s: &Scene) {
    let p = crate::prefs::get();
    let c = |c: [f32; 3]| Color32::from_rgb((c[0].min(1.0) * 255.0) as u8, (c[1].min(1.0) * 255.0) as u8, (c[2].min(1.0) * 255.0) as u8);
    let (a, b) = match s.back {
        Backdrop::User => (p.top, p.bottom),
        Backdrop::Plain => (s.top, s.top),
        _ => (s.top, s.bottom),
    };
    let mut m = egui::Mesh::default();
    for (q, k) in [(r.left_top(), c(a)), (r.right_top(), c(a)), (r.right_bottom(), c(b)), (r.left_bottom(), c(b))] {
        m.colored_vertex(q, k);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    painter.add(m);
}

fn swatch(ui: &egui::Ui, r: egui::Rect, s: &Scene) {
    backdrop(ui.painter(), r, s);
    if s.floor_shadow {
        ui.painter().add(egui::Shape::ellipse_filled(pos2(r.center().x, r.bottom() - 5.0), vec2(11.0, 2.5), Color32::from_black_alpha(60)));
    }
    let mut ball = Appearance::plain([0.8, 0.81, 0.83]);
    ball.roughness = 0.3;
    draw_ball(ui, egui::Rect::from_center_size(r.center(), vec2(14.0, 14.0)), &ball);
    ui.painter().rect_stroke(r, 1.0, Stroke::new(1.0, Color32::from_rgb(170, 176, 188)), egui::StrokeKind::Inside);
}

fn slider(ui: &mut egui::Ui, t: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>) -> bool {
    ui.label(t);
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 62.0).max(60.0);
        ui.add(egui::Slider::new(v, range).max_decimals(2)).changed()
    }).inner
}

fn edit_panel(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(mut e) = cad.look_edit.take() else { return };
    let title = if matches!(*e, Edit::Look { .. }) { "Appearance" } else { "Decal" };
    let (ok, no) = crate::ui::pm_header(ui, title, if matches!(*e, Edit::Look { .. }) { Icon::Appearance } else { Icon::Decal });
    let was = format!("{e:?}");
    match &mut *e {
        Edit::Look { level, a, group, .. } => look_fields(ui, cad, level, a, group),
        Edit::Decal { id, .. } => decal_fields(ui, cad, *id),
    }
    let changed = format!("{e:?}") != was;
    cad.look_edit = Some(e);
    let key = egui::Id::new("look_targets");
    // The features of faces are found a frame after they are clicked.
    let picked = format!("{:?} {:?}", cad.selection, chosen_features(cad));
    let other = ui.ctx().data(|d| d.get_temp::<String>(key)) != Some(picked.clone());
    ui.ctx().data_mut(|d| d.insert_temp(key, picked));
    if changed || other {
        apply(cad);
    }
    let free = ui.ctx().memory(|m| m.focused().is_none());
    if ok {
        // At least what was chosen is there, even if nothing was touched.
        finish(cad);
    } else if no || free && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel(cad);
        cad.selection.clear();
    }
}

fn look_fields(ui: &mut egui::Ui, cad: &mut Cad, level: &mut Level, a: &mut Appearance, group: &mut usize) {
    group_opt(ui, "Selected Geometry", |ui| {
        // Part, Body, Feature and Face, as buttons with their icons.
        ui.horizontal(|ui| {
            for (l, icon, _) in Level::ALL {
                let tip = match l {
                    Level::Part => "The whole part",
                    Level::Body => "Bodies: click them, or a face of each",
                    Level::Feature => "Features: click them in the tree, or a face each made",
                    Level::Face => "Faces: click them",
                };
                if icon_button(ui, icon, 20.0, None, *level == l, true, tip).clicked() {
                    *level = l;
                }
            }
            let name = Level::ALL.iter().find(|x| x.0 == *level).map_or("", |x| x.2);
            ui.label(RichText::new(name).strong());
        });
        let mut n: Vec<String> = match level {
            Level::Part => vec![cad.doc.name.clone()],
            Level::Face => cad.selection.iter().filter_map(|s| if let Sel::Face(f) = s { Some(format!("Face<{}>", f + 1)) } else { None }).collect(),
            Level::Body => cad.selection.iter().filter_map(|s| cad.body_of(s)).map(|b| cad.body_name(b)).collect(),
            Level::Feature => chosen_features(cad).into_iter().filter_map(|id| feature_name(cad, id)).collect(),
        };
        n.dedup();
        ui.add(egui::Label::new(RichText::new(match (n.is_empty(), &level) {
            (true, Level::Face) => "Click the faces.".to_string(),
            (true, Level::Feature) => "Click features in the tree, or faces they made.".to_string(),
            (true, _) => "Click the bodies.".to_string(),
            _ if n.len() > 4 => format!("{} and {} more", n[..3].join(", "), n.len() - 3),
            _ => n.join(", "),
        }).weak()).wrap());
    });
    group_opt(ui, "Library", |ui| {
        if let (Some(x), _) = library_grid(ui, group, &a.name, false) {
            *a = x;
        }
    });
    group_opt(ui, "Color", |ui| {
        ui.label(RichText::new(a.name.as_str()).strong());
        ui.horizontal(|ui| {
            let mut b = a.color.map(|v| (v * 255.0).round() as u8);
            let r = ui.color_edit_button_srgb(&mut b);
            if r.changed() {
                a.color = b.map(|v| f32::from(v) / 255.0);
            }
            crate::theme::swatch(ui, &r, egui::Color32::from_rgb(b[0], b[1], b[2]));
            for c in [[0.93, 0.93, 0.92], [0.5, 0.51, 0.53], [0.06, 0.06, 0.07], [0.75, 0.05, 0.05], [0.95, 0.4, 0.03], [0.95, 0.75, 0.05], [0.06, 0.45, 0.14], [0.06, 0.18, 0.65]] {
                let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                ui.painter().rect(r, 2.0, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8), Stroke::new(1.0, Color32::from_rgb(150, 156, 168)), egui::StrokeKind::Inside);
                if resp.clicked() {
                    a.color = c.map(|v: f64| v as f32);
                }
            }
        });
    });
    group_opt(ui, "Illumination", |ui| {
        let mut gloss = 1.0 - a.roughness;
        if slider(ui, "Shininess", &mut gloss, 0.0..=1.0) {
            a.roughness = 1.0 - gloss;
        }
        slider(ui, "Reflection (metal)", &mut a.metallic, 0.0..=1.0);
        slider(ui, "Transparency", &mut a.transparency, 0.0..=1.0);
        slider(ui, "Luminous intensity", &mut a.glow, 0.0..=1.0);
    });
    group_opt(ui, "Texture", |ui| {
        let now = a.texture.map_or("None", |t| t.pattern.name());
        egui::ComboBox::from_id_salt("look_texture").width(ui.available_width() - 8.0).selected_text(now).show_ui(ui, |ui| {
            if ui.selectable_label(a.texture.is_none(), "None").clicked() {
                a.texture = None;
            }
            for (p, n) in Pattern::ALL {
                if ui.selectable_label(a.texture.is_some_and(|t| t.pattern == p), n).clicked() {
                    a.texture = Some(Texture { pattern: p, size: a.texture.map_or(20.0, |t| t.size), angle: a.texture.map_or(0.0, |t| t.angle) });
                }
            }
        });
        if let Some(t) = &mut a.texture {
            num_field(ui, "Size", &mut t.size, 0.5, 0.01..=1e5, "mm");
            num_field(ui, "Rotation", &mut t.angle, 1.0, -360.0..=360.0, "°");
        }
    });
}

fn decal_fields(ui: &mut egui::Ui, cad: &mut Cad, id: u32) {
    let Some(i) = cad.doc.decals.iter().position(|d| d.id == id) else { return };
    let mut d = cad.doc.decals[i].clone();
    let face = crate::scene::find_face(cad, &d.face);
    group_opt(ui, "Decal", |ui| {
        ui.text_edit_singleline(&mut d.name);
        ui.label(RichText::new(face.map_or("The face no longer exists. Click another one.".into(), |f| format!("Face<{}>. Click another place to move it there.", f + 1))).weak());
        if !crate::platform::WEB && ui.button("Other picture...").clicked() {
            match pick_picture().map(|(_, b)| b.and_then(|b| picture(&b))) {
                Some(Ok((p, ratio))) => {
                    d.image = p;
                    d.height = d.width / ratio;
                }
                Some(Err(e)) => {
                    cad.set_status(e.clone());
                    cad.notice = Some(crate::import_ui::Notice { title: "Decal".into(), text: e, convert: None });
                }
                None => {}
            }
        }
    });
    let lock_id = egui::Id::new("decal_lock");
    let mut lock = ui.ctx().data(|m| m.get_temp::<bool>(lock_id)).unwrap_or(true);
    let ratio = d.width / d.height.max(1e-9);
    group_opt(ui, "Size", |ui| {
        if num_field(ui, "Width", &mut d.width, 0.5, 0.01..=1e5, "mm") && lock {
            d.height = d.width / ratio;
        }
        if num_field(ui, "Height", &mut d.height, 0.5, 0.01..=1e5, "mm") && lock {
            d.width = d.height * ratio;
        }
        ui.checkbox(&mut lock, "Fixed aspect ratio");
        if ui.button("Fit to face").clicked() {
            if let Some(f) = face.and_then(|f| cad.out.faces.get(f)) {
                let pts: Vec<DVec3> = f.edges.iter().filter_map(|e| cad.out.edges.get(*e)).flat_map(|e| e.points.clone()).collect();
                let (x, y, _) = looks::decal_frame(f, d.at);
                let span = |v: DVec3| pts.iter().map(|p| p.dot(v)).fold((f64::INFINITY, f64::NEG_INFINITY), |a, b| (a.0.min(b), a.1.max(b)));
                let (a, b) = (span(x), span(y));
                if f.planar && a.0.is_finite() {
                    (d.width, d.height, d.angle) = (a.1 - a.0, b.1 - b.0, 0.0);
                    d.at += x * ((a.0 + a.1) / 2.0 - d.at.dot(x)) + y * ((b.0 + b.1) / 2.0 - d.at.dot(y));
                }
            }
        }
    });
    group_opt(ui, "Position", |ui| {
        if let Some(f) = face.and_then(|f| cad.out.faces.get(f)) {
            let (x, y, _) = looks::decal_frame(f, d.at);
            let (mut dx, mut dy) = (0.0, 0.0);
            let moved = num_field(ui, "Move right", &mut dx, 0.2, -1e5..=1e5, "mm") | num_field(ui, "Move up", &mut dy, 0.2, -1e5..=1e5, "mm");
            if moved {
                let q = d.at + x * dx + y * dy;
                // It stays on round faces.
                d.at = match (f.planar, f.axis, f.radius) {
                    (false, Some((o, z)), Some(r)) => {
                        let z = z.normalize_or(DVec3::Z);
                        let h = o + z * z.dot(q - o);
                        h + (q - h).normalize_or(DVec3::X) * r
                    }
                    _ => q,
                };
            }
        }
        num_field(ui, "Rotation", &mut d.angle, 1.0, -360.0..=360.0, "°");
        ui.checkbox(&mut d.flip, "Mirror");
        slider(ui, "Opacity", &mut d.opacity, 0.0..=1.0);
    });
    ui.ctx().data_mut(|m| m.insert_temp(lock_id, lock));
    if cad.doc.decals[i] != d {
        cad.doc.decals[i] = d;
    }
}

/// Edit Appearance and Apply Scene, above the model.
pub fn toolbar(ui: &mut egui::Ui, cad: &mut Cad) {
    if icon_button(ui, Icon::Appearance, 20.0, None, matches!(cad.look_edit.as_deref(), Some(Edit::Look { .. })), true, "Edit Appearance").clicked() {
        start_look(cad, selected_level(cad));
    }
    let r = icon_button(ui, Icon::Scene, 20.0, None, false, true, "Apply Scene");
    egui::Popup::menu(&r).show(|ui| {
        let now = looks::scene_of(cad).name;
        for (g, list) in scenes() {
            ui.label(RichText::new(g).weak());
            for s in list {
                let name = s.name.clone();
                if crate::icons::menu_toggle_with(ui, now == name, &name, |p, r| scene_swatch(p, r, &s)).clicked() {
                    looks::set_scene(cad, s);
                    ui.close();
                }
            }
        }
    });
}

/// In the menu of the right mouse button.
pub fn menu(cad: &mut Cad, item: &mut dyn FnMut(&str) -> bool, hit: Option<Sel>, at: Option<DVec3>) {
    if cad.in_assembly() || cad.sketch.is_some() || cad.pm.is_some() {
        return;
    }
    let Some(Sel::Face(f)) = hit else { return };
    for (t, l) in [("Appearance: Face...", Level::Face), ("Appearance: Feature...", Level::Feature), ("Appearance: Body...", Level::Body), ("Appearance: Part...", Level::Part)] {
        if item(t) {
            if !cad.is_selected(Sel::Face(f)) {
                cad.selection = vec![Sel::Face(f)];
            }
            start_look(cad, l);
        }
    }
    if !crate::platform::WEB && item("Add Decal...") {
        new_decal(cad, Some(f), at);
    }
}
