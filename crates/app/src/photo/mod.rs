//! Render Tools: a realistic picture of the part or assembly, as PhotoView
//! 360 makes one. The path tracer is in `trace`; here the model is taken
//! from the window, the work is spread over the cores (a few rows per frame
//! in the browser), and the Final Render window shows and saves it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use glam::Vec3;
use bevy_egui::egui::{self, Color32, RichText, TextureHandle, TextureOptions, vec2};
use mendy_document::looks::Appearance;

use crate::state::Cad;
use crate::view::ViewInfo;
use mendy_photo as trace;
use trace::{Aux, Backdrop, Camera, FaceMap, Mat, Tri, World, linear};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Viewport,
    Hd720,
    Hd1080,
    Square,
}

impl Size {
    const ALL: [(Size, &'static str); 4] = [(Size::Viewport, "As the viewport"), (Size::Hd720, "1280 × 720"), (Size::Hd1080, "1920 × 1080"), (Size::Square, "1024 × 1024")];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub size: Size,
    /// Samples per pixel.
    pub passes: u32,
    pub denoise: bool,
    pub floor: bool,
    pub exposure: f32,
}

impl Default for Options {
    fn default() -> Self {
        Options { size: Size::Viewport, passes: 64, denoise: true, floor: true, exposure: 1.0 }
    }
}

const QUALITY: [(u32, &str); 4] = [(16, "Draft (16 passes)"), (64, "Good (64 passes)"), (256, "Better (256 passes)"), (1024, "Best (1024 passes)")];

/// What the Final Render window holds.
#[derive(Default)]
pub struct Photo {
    pub open: bool,
    pub opts: Options,
    /// Asked for from the ribbon: a render to begin (true: a quick preview).
    pub start: Option<bool>,
    job: Option<Job>,
    texture: Option<TextureHandle>,
    seen: u32,
    /// The last picture shown, to save.
    picture: Option<(usize, usize, Vec<u8>)>,
    /// For tests: this size instead, and frames waited before starting.
    auto_size: Option<(usize, usize)>,
    auto_wait: u32,
}

impl std::fmt::Debug for Photo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Photo").field("open", &self.open).finish()
    }
}

/// What the render has made so far, shared with the threads.
struct Shared {
    picture: Mutex<Option<(usize, usize, Vec<u8>)>>,
    version: AtomicU32,
    passes: AtomicU32,
    stop: AtomicBool,
    done: AtomicBool,
}

struct Job {
    shared: Arc<Shared>,
    total: u32,
    size: (usize, usize),
    began: bevy::platform::time::Instant,
    ended: Option<f64>,
    /// In the browser: the work, done a little each frame.
    inline: Option<Box<Inline>>,
}

struct Inline {
    world: World,
    color: Vec<Vec3>,
    aux: Vec<Aux>,
    pass: u32,
    row: usize,
    denoise: bool,
    exposure: f32,
    shown: bevy::platform::time::Instant,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------
// The model as the renderer sees it
// ---------------------------------------------------------------------

fn mat_of(a: &Appearance) -> Mat {
    Mat {
        color: linear(a.color),
        metallic: a.metallic.clamp(0.0, 1.0),
        roughness: a.roughness.clamp(0.02, 1.0),
        transparency: a.transparency.clamp(0.0, 1.0),
        glow: a.glow.max(0.0),
        texture: a.texture.map(|t| (t.pattern, t.size as f32, t.angle as f32)),
    }
}

/// The picture's size for these options.
fn size_of(opts: &Options, vi: &ViewInfo, preview: bool) -> (usize, usize) {
    let (w, h) = match opts.size {
        Size::Viewport => (vi.viewport.width().max(64.0) as usize, vi.viewport.height().max(64.0) as usize),
        Size::Hd720 => (1280, 720),
        Size::Hd1080 => (1920, 1080),
        Size::Square => (1024, 1024),
    };
    if preview { ((w / 2).max(32), (h / 2).max(32)) } else { (w, h) }
}

/// Everything the renderer needs, from what is shown now.
pub fn world(cad: &Cad, vi: &ViewInfo, size: (usize, usize), floor: bool) -> World {
    let out = &cad.out;
    let m = &out.mesh;
    let mut mats: Vec<Mat> = cad.looks.list.iter().map(mat_of).collect();
    let mut plain: HashMap<[u32; 3], u32> = HashMap::new();
    let part = Appearance { color: cad.doc.color, ..cad.doc.look.clone().unwrap_or_else(|| Appearance::plain(cad.doc.color)) };
    let mut tris = Vec::with_capacity(m.indices.len() / 3);
    for (k, t) in m.indices.chunks_exact(3).enumerate() {
        let f = m.tri_face.get(k).copied().unwrap_or(usize::MAX);
        let Some(info) = out.faces.get(f) else { continue };
        if cad.body_hidden(info.solid) {
            continue;
        }
        let mat = match cad.looks.face.get(f).copied().filter(|n| *n > 0) {
            Some(n) => n as u32 - 1,
            None => {
                // Plain: the part's color, or in an assembly each part's own.
                let c = match cad.tint.get(k) {
                    Some(c) if cad.in_assembly() => Vec3::new(c[0], c[1], c[2]),
                    _ => linear(part.color),
                };
                let key = [c.x.to_bits(), c.y.to_bits(), c.z.to_bits()];
                *plain.entry(key).or_insert_with(|| {
                    let mut x = if cad.in_assembly() { mat_of(&Appearance::plain([0.5; 3])) } else { mat_of(&part) };
                    x.color = c;
                    mats.push(x);
                    mats.len() as u32 - 1
                })
            }
        };
        let p = [0, 1, 2].map(|i| Vec3::from(m.positions[t[i] as usize]));
        let n = [0, 1, 2].map(|i| m.normals.get(t[i] as usize).map_or(Vec3::Y, |n| Vec3::from(*n)));
        tris.push(Tri { p, n, mat, face: f as u32 });
    }
    let faces = out
        .faces
        .iter()
        .map(|f| FaceMap { planar: f.planar, normal: f.normal.as_vec3(), center: f.center.as_vec3(), axis: f.axis.map(|(o, d)| (o.as_vec3(), d.as_vec3())), radius: f.radius.unwrap_or(1.0) as f32 })
        .collect();
    let scene = crate::looks::scene_of(cad);
    let (top, bottom) = crate::looks::back_colors(cad);
    // The picture shows at least what the viewport does.
    let k = (vi.viewport.width() / size.0 as f32).max(vi.viewport.height() / size.1 as f32);
    let (lo, hi) = out.bbox.map_or((Vec3::ZERO, Vec3::ONE), |(a, b)| (a.as_vec3(), b.as_vec3()));
    let reach = (hi - lo).length().max(1.0);
    // Bevy's vectors, as the renderer's.
    let g = |v: bevy::math::Vec3| Vec3::from_array(v.to_array());
    let camera = Camera { target: g(vi.target), right: g(vi.right()), up: g(vi.up()), forward: g(vi.forward()), scale: vi.scale * k, eye: vi.eye, size, back: reach * 2.0 + g(vi.target).distance((lo + hi) / 2.0) };
    // A studio light: from above, a little to the right of and in front of
    // the eye, so that tops, sides and fronts each get their own shade.
    let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize_or_zero();
    let key = Vec3::Y * 1.0 + flat(g(vi.right())) * 0.45 - flat(g(vi.forward())) * 0.35;
    let p = crate::prefs::get();
    let key_power = 1.25 * scene.sun * p.brightness;
    let floor = (floor && out.bbox.is_some()).then(|| lo.y - reach * 1e-4);
    World::new(tris, mats, faces, scene, Backdrop { top: linear(top), bottom: linear(bottom) }, camera, key, key_power, floor)
}

// ---------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------

/// Whether to show the picture after this pass: the first and the last,
/// and between them now and then (showing takes time too: it is denoised).
fn shows_after(pass: u32, total: u32, since: f64, cost: f64) -> bool {
    pass == 1 || pass == total || since > (cost * 6.0).max(4.0)
}

fn picture(world: &World, color: &[Vec3], aux: &[Aux], passes: u32, denoise: bool, exposure: f32) -> Vec<u8> {
    let (w, h) = world.camera.size;
    let avg: Vec<Vec3> = color.iter().map(|c| *c / passes.max(1) as f32).collect();
    // Grain goes with more passes: less smoothing.
    let shown = if denoise { trace::denoise(&avg, aux, w, h, (8.0 / (passes as f32).sqrt()).clamp(0.25, 2.5)) } else { avg };
    trace::to_rgba(&shown, exposure)
}

fn start(cad: &Cad, vi: &ViewInfo, opts: &Options, preview: bool) -> Job {
    let size = cad.photo.auto_size.unwrap_or_else(|| size_of(opts, vi, preview));
    let total = if preview { 8 } else { opts.passes };
    let began = bevy::platform::time::Instant::now();
    let world = world(cad, vi, size, opts.floor);
    #[cfg(debug_assertions)]
    bevy::log::info!("render scene: {:?} (triangles, nodes, largest leaf), made in {:.0} ms", world.stats(), began.elapsed().as_secs_f64() * 1000.0);
    let _ = began;
    let shared = Arc::new(Shared { picture: Mutex::new(None), version: AtomicU32::new(0), passes: AtomicU32::new(0), stop: AtomicBool::new(false), done: AtomicBool::new(false) });
    let (denoise, exposure) = (opts.denoise, opts.exposure);
    let mut job = Job { shared: shared.clone(), total, size, began: bevy::platform::time::Instant::now(), ended: None, inline: None };
    let n = size.0 * size.1;
    if crate::platform::WEB {
        job.inline = Some(Box::new(Inline { world, color: vec![Vec3::ZERO; n], aux: vec![Aux::default(); n], pass: 0, row: 0, denoise, exposure, shown: bevy::platform::time::Instant::now() }));
        return job;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let spawned = std::thread::Builder::new().name("render".into()).spawn(move || {
            let (w, h) = world.camera.size;
            let mut color = vec![Vec3::ZERO; w * h];
            let mut aux = vec![Aux::default(); w * h];
            let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
            const ROWS: usize = 8;
            let (mut shown, mut cost) = (bevy::platform::time::Instant::now(), 0.0);
            for pass in 0..total {
                if shared.stop.load(Ordering::Relaxed) {
                    return;
                }
                let began = bevy::platform::time::Instant::now();
                {
                    let blocks = Mutex::new(color.chunks_mut(w * ROWS).zip(aux.chunks_mut(w * ROWS)).enumerate());
                    std::thread::scope(|s| {
                        for _ in 0..cores {
                            s.spawn(|| {
                                loop {
                                    let next = blocks.lock().ok().and_then(|mut b| b.next());
                                    let Some((i, (c, a))) = next else { break };
                                    if shared.stop.load(Ordering::Relaxed) {
                                        break;
                                    }
                                    let rows = i * ROWS..(i * ROWS + ROWS).min(h);
                                    world.pass(pass, rows, c, a);
                                }
                            });
                        }
                    });
                }
                if shared.stop.load(Ordering::Relaxed) {
                    return;
                }
                shared.passes.store(pass + 1, Ordering::Relaxed);
                let traced = began.elapsed().as_secs_f64() * 1000.0;
                if shows_after(pass + 1, total, shown.elapsed().as_secs_f64(), cost) {
                    let px = picture(&world, &color, &aux, pass + 1, denoise, exposure);
                    cost = began.elapsed().as_secs_f64() - traced / 1000.0;
                    shown = bevy::platform::time::Instant::now();
                    #[cfg(debug_assertions)]
                    bevy::log::info!("render pass {}: traced in {traced:.0} ms, shown in {:.0} ms", pass + 1, began.elapsed().as_secs_f64() * 1000.0 - traced);
                    if let Ok(mut p) = shared.picture.lock() {
                        *p = Some((w, h, px));
                    }
                    shared.version.fetch_add(1, Ordering::Relaxed);
                    crate::platform::wake();
                }
            }
            shared.done.store(true, Ordering::Relaxed);
            crate::platform::wake();
        });
        if let Err(e) = spawned {
            bevy::log::error!("No thread for the render: {e}");
            job.shared.done.store(true, Ordering::Relaxed);
        }
    }
    job
}

impl Job {
    /// In the browser: a little more of the work, for about `ms`.
    fn work(&mut self, ms: f64) {
        let Some(x) = self.inline.as_mut() else { return };
        let began = bevy::platform::time::Instant::now();
        let (w, h) = x.world.camera.size;
        while x.pass < self.total && began.elapsed().as_secs_f64() * 1000.0 < ms {
            let rows = x.row..(x.row + 4).min(h);
            let (a, b) = (rows.start * w, rows.end * w);
            x.world.pass(x.pass, rows.clone(), &mut x.color[a..b], &mut x.aux[a..b]);
            x.row = rows.end;
            if x.row >= h {
                x.row = 0;
                x.pass += 1;
                self.shared.passes.store(x.pass, Ordering::Relaxed);
                if shows_after(x.pass, self.total, x.shown.elapsed().as_secs_f64(), 0.5) {
                    x.shown = bevy::platform::time::Instant::now();
                    let px = picture(&x.world, &x.color, &x.aux, x.pass, x.denoise, x.exposure);
                    if let Ok(mut p) = self.shared.picture.lock() {
                        *p = Some((w, h, px));
                    }
                    self.shared.version.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        if x.pass >= self.total {
            self.shared.done.store(true, Ordering::Relaxed);
        }
    }

    fn done(&self) -> bool {
        self.shared.done.load(Ordering::Relaxed)
    }
}

// ---------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------

/// Render Tools in the CommandManager.
pub fn ribbon(ui: &mut egui::Ui, cad: &mut Cad, big: f32) {
    use crate::icons::{Badge, Icon, icon_button};
    let busy = cad.photo.job.as_ref().is_some_and(|j| !j.done());
    if icon_button(ui, Icon::Render, big, Some("Final\nRender"), cad.photo.open && busy, true, "Renders a realistic picture of the model, with its appearances and scene.").clicked() {
        cad.photo.open = true;
        cad.photo.start = Some(false);
    }
    if icon_button(ui, Icon::Badged(&Icon::Render, Badge::Eye), big, Some("Preview\nRender"), false, true, "A quick, rough render, to see the lighting and appearances.").clicked() {
        cad.photo.open = true;
        cad.photo.start = Some(true);
    }
    if icon_button(ui, Icon::Badged(&Icon::Render, Badge::Cog), big, Some("Render\nOptions"), false, true, "Size, quality, floor and denoising of the render.").clicked() {
        cad.photo.open = true;
    }
    ui.separator();
    if icon_button(ui, Icon::Appearance, big, Some("Edit\nAppearance"), false, !cad.in_assembly(), "Colors and materials of faces, bodies and the part. In an assembly, drag appearances from the DisplayManager.").clicked() {
        crate::looks_ui::start_look(cad, crate::looks_ui::Level::Part);
    }
    if icon_button(ui, Icon::Scene, big, Some("Edit\nScene"), false, true, "The background, lighting and floor around the model.").clicked() {
        cad.show_display = true;
        cad.display_tab = crate::looks_ui::Tab::Scene;
    }
}

/// The Final Render window, and the work of a render going on.
pub fn window(ctx: &egui::Context, cad: &mut Cad, vi: &ViewInfo) {
    automation(cad);
    if let Some(preview) = cad.photo.start.take() {
        if cad.out.mesh.indices.is_empty() {
            cad.set_status("There is nothing to render yet.");
        } else {
            let opts = cad.photo.opts.clone();
            let job = start(cad, vi, &opts, preview);
            cad.photo.job = Some(job);
            cad.photo.seen = 0;
        }
    }
    let photo = &mut cad.photo;
    if let Some(job) = photo.job.as_mut() {
        if !job.done() {
            job.work(25.0);
            ctx.request_repaint_after(std::time::Duration::from_millis(if job.inline.is_some() { 0 } else { 250 }));
        } else if job.ended.is_none() {
            job.ended = Some(job.began.elapsed().as_secs_f64());
        }
        let v = job.shared.version.load(Ordering::Relaxed);
        if v != photo.seen {
            photo.seen = v;
            if let Some((w, h, px)) = job.shared.picture.lock().ok().and_then(|p| p.clone()) {
                let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
                match &mut photo.texture {
                    Some(t) if t.size() == [w, h] => t.set(img, TextureOptions::LINEAR),
                    _ => photo.texture = Some(ctx.load_texture("render", img, TextureOptions::LINEAR)),
                }
                photo.picture = Some((w, h, px));
            }
        }
    }
    if !photo.open {
        return;
    }
    let mut open = true;
    let mut todo: Option<&str> = None;
    egui::Window::new("Final Render").open(&mut open).default_size(vec2(900.0, 620.0)).resizable(true).collapsible(false).show(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            let busy = photo.job.as_ref().is_some_and(|j| !j.done());
            if busy {
                if ui.button("Stop").clicked() {
                    todo = Some("stop");
                }
            } else if ui.button("Render").clicked() {
                todo = Some("render");
            }
            if ui.add_enabled(photo.picture.is_some() && !busy, egui::Button::new("Save Image...")).clicked() {
                todo = Some("save");
            }
            ui.separator();
            let o = &mut photo.opts;
            egui::ComboBox::from_id_salt("render_size").selected_text(Size::ALL.iter().find(|s| s.0 == o.size).map_or("", |s| s.1)).show_ui(ui, |ui| {
                for (s, t) in Size::ALL {
                    ui.selectable_value(&mut o.size, s, t);
                }
            });
            egui::ComboBox::from_id_salt("render_quality").selected_text(QUALITY.iter().find(|q| q.0 == o.passes).map_or("", |q| q.1)).show_ui(ui, |ui| {
                for (n, t) in QUALITY {
                    ui.selectable_value(&mut o.passes, n, t);
                }
            });
            ui.checkbox(&mut o.denoise, "Denoise");
            ui.checkbox(&mut o.floor, "Floor");
            ui.add(egui::Slider::new(&mut o.exposure, 0.3..=3.0).text("Exposure").max_decimals(2));
        });
        ui.separator();
        // The picture, as large as fits.
        let room = ui.available_size() - vec2(0.0, 22.0);
        let (rect, _) = ui.allocate_exact_size(room.max(vec2(64.0, 64.0)), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(40, 42, 46));
        if let Some(t) = &photo.texture {
            let [w, h] = t.size();
            let k = (rect.width() / w as f32).min(rect.height() / h as f32);
            let r = egui::Rect::from_center_size(rect.center(), vec2(w as f32, h as f32) * k);
            ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Click Render: the picture gets clearer pass by pass.", egui::FontId::proportional(14.0), Color32::from_gray(200));
        }
        let line = match &photo.job {
            Some(j) => {
                let done = j.shared.passes.load(Ordering::Relaxed);
                let secs = j.ended.unwrap_or_else(|| j.began.elapsed().as_secs_f64());
                let left = if done > 0 && done < j.total { format!(", about {} left", duration(secs / done as f64 * (j.total - done) as f64)) } else { String::new() };
                format!("{} × {} · pass {done} of {}{left} · {}{}", j.size.0, j.size.1, j.total, duration(secs), if j.done() && done >= j.total { " · done" } else { "" })
            }
            None => "Uses the appearances, the scene and the view of the viewport.".into(),
        };
        ui.label(RichText::new(line).weak());
    });
    match todo {
        Some("render") => photo.start = Some(false),
        Some("stop") => {
            if let Some(j) = &photo.job {
                j.shared.stop.store(true, Ordering::Relaxed);
                j.shared.done.store(true, Ordering::Relaxed);
            }
        }
        Some("save") => save(cad),
        _ => {}
    }
    if !open {
        cad.photo.open = false;
        cad.photo.job = None;
    }
}

fn duration(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 60 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{s} s") }
}

fn save(cad: &mut Cad) {
    let Some((w, h, px)) = cad.photo.picture.clone() else { return };
    let bytes = mendy_document::import::png(w, h, &px);
    let name = format!("{} Render", cad.doc.name);
    if crate::platform::WEB {
        crate::platform::download(&format!("{name}.png"), &bytes);
        return;
    }
    let Some(path) = crate::platform::save_path("PNG picture", "png", &name) else { return };
    match std::fs::write(&path, bytes) {
        Ok(()) => cad.set_status(format!("Saved {}.", path.display())),
        Err(e) => cad.set_status(format!("Could not save the picture: {e}")),
    }
}

/// For tests (debug builds): MENDY_RENDER=<file.png> renders once the model
/// is built, saves the picture there and quits. MENDY_RENDER_PASSES and
/// MENDY_RENDER_SIZE=<w>x<h> change the defaults.
fn automation(cad: &mut Cad) {
    #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
    {
        let Ok(path) = std::env::var("MENDY_RENDER") else { return };
        if cad.photo.job.is_none() && cad.photo.start.is_none() {
            if cad.out.mesh.indices.is_empty() || cad.loading.is_some() || cad.needs_rebuild || cad.lent {
                cad.photo.auto_wait = 0;
                return;
            }
            // A moment for the view to fit the model.
            cad.photo.auto_wait += 1;
            if cad.photo.auto_wait < 60 {
                return;
            }
            if let Some(n) = std::env::var("MENDY_RENDER_PASSES").ok().and_then(|n| n.parse().ok()) {
                cad.photo.opts.passes = n;
            }
            if let Some((w, h)) = std::env::var("MENDY_RENDER_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))) {
                cad.photo.opts.size = Size::Viewport;
                cad.photo.auto_size = Some((w, h));
            }
            cad.photo.open = true;
            cad.photo.start = Some(false);
            return;
        }
        if let Some(j) = &cad.photo.job {
            if j.done() && j.shared.passes.load(Ordering::Relaxed) >= j.total {
                if let Some((w, h, px)) = j.shared.picture.lock().ok().and_then(|p| p.clone()) {
                    let _ = std::fs::write(&path, mendy_document::import::png(w, h, &px));
                    bevy::log::info!("Render saved to {path} ({w}×{h}, {} passes, {:.1} s)", j.total, j.began.elapsed().as_secs_f64());
                }
                std::process::exit(0);
            }
        }
    }
    let _ = cad;
}
