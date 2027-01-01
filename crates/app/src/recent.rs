//! Documents that were opened or saved lately, with a small picture of each.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use bevy::prelude::*;
use bevy_egui::egui;
use mendy_document::plot::{self, Prim};
use mendy_document::{DVec2, DVec3};

use crate::commands::KernelRes;
use crate::icons::Icon;
use crate::platform;
use crate::state::Cad;

/// Size of the pictures, and how many documents are remembered.
pub const W: usize = 256;
pub const H: usize = 160;
/// They are drawn this much larger, then smoothed.
const FINE: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Part,
    Assembly,
    Drawing,
}

impl Kind {
    pub fn of(name: &str) -> Option<Kind> {
        use mendy_document::files;
        Some(match files::kind(name)? {
            files::Kind::Part => Kind::Part,
            files::Kind::Assembly => Kind::Assembly,
            files::Kind::Drawing => Kind::Drawing,
        })
    }

    pub fn icon(self) -> Icon {
        match self {
            Kind::Part => Icon::Part,
            Kind::Assembly => Icon::Assembly,
            Kind::Drawing => Icon::Drawing,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Part => "Part",
            Kind::Assembly => "Assembly",
            Kind::Drawing => "Drawing",
        }
    }

    pub fn color(self) -> egui::Color32 {
        match self {
            Kind::Part => egui::Color32::from_rgb(214, 152, 22),
            Kind::Assembly => egui::Color32::from_rgb(44, 108, 214),
            Kind::Drawing => egui::Color32::from_rgb(38, 148, 110),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// Seconds since 1970.
    pub time: f64,
    pub kind: Kind,
    pub missing: bool,
}

impl Entry {
    pub fn name(&self) -> String {
        self.path.file_stem().map_or(String::new(), |n| n.to_string_lossy().into_owned())
    }

    pub fn folder(&self) -> String {
        self.path.parent().and_then(Path::file_name).map_or(String::new(), |n| n.to_string_lossy().into_owned())
    }
}

static LIST: Mutex<Option<Vec<Entry>>> = Mutex::new(None);

/// Where they are remembered; the browser has no files to come back to.
pub fn dir() -> Option<PathBuf> {
    if platform::WEB || cfg!(test) {
        return None;
    }
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        return Some(var("APPDATA")?.join("Mendy CAD"));
    }
    if cfg!(target_os = "macos") {
        return Some(var("HOME")?.join("Library/Application Support/Mendy CAD"));
    }
    var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share"))).map(|d| d.join("mendy-cad"))
}

fn now() -> f64 {
    if platform::WEB {
        return 0.0;
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn parse(text: &str) -> Vec<Entry> {
    let rows: Vec<(String, f64)> = serde_json::from_str(text).unwrap_or_default();
    rows.into_iter().filter_map(|(p, time)| Some(Entry { kind: Kind::of(&p)?, path: PathBuf::from(p), time, missing: false })).collect()
}

fn list() -> MutexGuard<'static, Option<Vec<Entry>>> {
    let mut l = LIST.lock().unwrap_or_else(|e| e.into_inner());
    if l.is_none() {
        let mut v = dir().and_then(|d| std::fs::read_to_string(d.join("recent.json")).ok()).map_or(vec![], |s| parse(&s));
        v.iter_mut().for_each(|e| e.missing = !e.path.exists());
        *l = Some(v);
    }
    l
}

pub fn entries() -> Vec<Entry> {
    list().clone().unwrap_or_default()
}

/// The file with the picture of a document.
fn picture_file(path: &Path) -> Option<PathBuf> {
    // FNV-1a: the same in every version of the program.
    let hash = path.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    Some(dir()?.join("thumbnails").join(format!("{hash:016x}.rgb")))
}

fn store(v: &[Entry]) {
    let Some(d) = dir() else { return };
    let rows: Vec<(String, f64)> = v.iter().map(|e| (e.path.to_string_lossy().into_owned(), e.time)).collect();
    let _ = std::fs::create_dir_all(&d);
    if let Ok(text) = serde_json::to_string(&rows) {
        // Not in place: a crash must not leave half a list.
        let part = d.join("recent.json.part");
        if std::fs::write(&part, text).is_ok() {
            let _ = std::fs::rename(&part, d.join("recent.json"));
        }
    }
}

fn change(f: impl FnOnce(&mut Vec<Entry>)) {
    let mut l = list();
    let v = l.get_or_insert_default();
    let before: Vec<PathBuf> = v.iter().map(|e| e.path.clone()).collect();
    f(v);
    v.truncate(crate::prefs::get().recent as usize);
    for p in before.iter().filter(|p| !v.iter().any(|e| e.path == **p)) {
        if let Some(f) = picture_file(p) {
            let _ = std::fs::remove_file(f);
        }
    }
    store(v);
}

pub fn remove(path: &Path) {
    change(|v| v.retain(|e| e.path != path));
}

pub fn clear() {
    change(Vec::clear);
}

pub fn set_missing(path: &Path) {
    if let Some(e) = list().iter_mut().flatten().find(|e| e.path == path) {
        e.missing = true;
    }
}

/// The picture of a document, three bytes per pixel.
pub fn picture(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(picture_file(path)?).ok().filter(|b| b.len() == W * H * 3)
}

/// "5 minutes ago"
pub fn ago(time: f64) -> String {
    let s = (now() - time).max(0.0);
    let some = |n: f64, unit: &str| {
        let n = n.floor() as u64;
        format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
    };
    match s {
        s if s < 60.0 => "Just now".into(),
        s if s < 3600.0 => some(s / 60.0, "minute"),
        s if s < 86400.0 => some(s / 3600.0, "hour"),
        s if s < 2.0 * 86400.0 => "Yesterday".into(),
        s if s < 30.0 * 86400.0 => some(s / 86400.0, "day"),
        s if s < 365.0 * 86400.0 => some(s / (30.0 * 86400.0), "month"),
        s => some(s / (365.0 * 86400.0), "year"),
    }
}

/// Open what was asked for, and remember what was opened or saved.
pub fn update(mut cad: ResMut<Cad>, kernel: NonSend<KernelRes>) {
    if cad.open_next.is_some() {
        if let Some(p) = cad.open_next.take() {
            if p.exists() {
                crate::bodies::open_source(&mut cad, p);
            } else {
                set_missing(&p);
                cad.set_status(format!("{} was moved or deleted.", p.display()));
            }
        }
        return;
    }
    if !cad.recent_note || cad.needs_rebuild {
        return;
    }
    cad.recent_note = false;
    let drawing = cad.in_drawing.then(|| cad.drawing.as_ref().map(|d| d.path.clone())).flatten();
    let Some(path) = drawing.clone().unwrap_or_else(|| cad.path.clone()) else { return };
    let path = std::path::absolute(&path).unwrap_or(path);
    let Some(kind) = Kind::of(&path.to_string_lossy()) else { return };
    let page = if drawing.is_some() { crate::drawing::front_page(&mut cad, &kernel.0) } else { None };
    // The picture in the file itself, if it was saved before the rebuild.
    if let Some(waits) = cad.preview_waits.take().filter(|w| w.is_for(&path)) {
        let shot = match (&page, drawing.is_some()) {
            (Some(p), true) => crate::preview::sheet(p),
            (None, true) => crate::preview::Shot::Later,
            _ => crate::preview::model(&mut cad),
        };
        crate::preview::finish(waits, &shot);
    } else if !cad.dirty_file && crate::preview::missing(&path) {
        // Opened, and from before files had one.
        match (&page, drawing.is_some()) {
            (Some(p), true) => crate::preview::add(&path, &crate::preview::sheet(p)),
            (None, true) => false,
            _ => crate::preview::add(&path, &crate::preview::model(&mut cad)),
        };
    }
    crate::looks::resolve(&mut cad);
    let pixels = if drawing.is_some() { page.map(|p| sheet(&p, W, H)) } else { Some(model(&cad, crate::camera::StdView::Trimetric.rotation(), W, H)) };
    if let (Some(px), Some(f)) = (pixels, picture_file(&path)) {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(f, px);
    }
    change(|v| {
        v.retain(|e| e.path != path);
        v.insert(0, Entry { path, time: now(), kind, missing: false });
    });
}

// ---------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
    depth: Vec<f32>,
}

impl Canvas {
    fn new(w: usize, h: usize, top: [f32; 3], bottom: [f32; 3]) -> Canvas {
        let (w, h) = (w * FINE, h * FINE);
        let px = (0..w * h).map(|i| mix(top, bottom, (i / w) as f32 / h as f32)).collect();
        Canvas { w, h, px, depth: vec![f32::INFINITY; w * h] }
    }

    /// Corners in pixels and depth, with a brightness each. What is seen
    /// through (`solid` below 1) tints what is behind it, and hides nothing.
    fn triangle(&mut self, p: [Vec3; 3], light: [f32; 3], color: [f32; 3], solid: f32) {
        let area = (p[1] - p[0]).truncate().perp_dot((p[2] - p[0]).truncate());
        if area.abs() < 1e-6 {
            return;
        }
        let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
        if hi.x < 0.0 || hi.y < 0.0 || lo.x > self.w as f32 || lo.y > self.h as f32 {
            return;
        }
        // A pixel on the edge between two triangles may be painted by both,
        // but tinted by one only: it is looked at a little beside its middle,
        // where no edge is likely to go through.
        let (beside, slack) = if solid < 1.0 { (Vec2::new(0.0137, 0.0071), 0.0) } else { (Vec2::ZERO, 1e-4) };
        let (x0, x1) = (lo.x.floor().max(0.0), hi.x.ceil().max(0.0).min((self.w - 1) as f32));
        for y in lo.y.floor().max(0.0) as usize..=(hi.y.ceil().max(0.0) as usize).min(self.h - 1) {
            // Only where the triangle is in this row: the box around a long
            // thin one, as a pipe seen at an angle, may be the whole picture.
            // A pixel more on both sides; what is inside is told below.
            let at = y as f32 + 0.5 + beside.y;
            let (mut l, mut r) = (x0, x1);
            for (u, v) in [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])] {
                let (u, e) = (u.truncate(), (v - u).truncate());
                let step = -e.y / area;
                if step.abs() < 1e-12 {
                    continue;
                }
                let x = (-slack - e.perp_dot(Vec2::new(0.5 + beside.x, at) - u) / area) / step;
                // Rounding moves the end more where the edge is almost level.
                let spare = 1.0 + 1e-5 / step.abs();
                if step > 0.0 { l = l.max(x - spare) } else { r = r.min(x + spare) }
            }
            if l > r {
                continue;
            }
            for x in l.floor() as usize..=(r.ceil() as usize).min(x1 as usize) {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) + beside;
                let b = (p[2] - p[1]).truncate().perp_dot(q - p[1].truncate()) / area;
                let c = (p[0] - p[2]).truncate().perp_dot(q - p[2].truncate()) / area;
                let a = 1.0 - b - c;
                if b < -slack || c < -slack || a < -slack {
                    continue;
                }
                let z = b * p[0].z + c * p[1].z + a * p[2].z;
                let i = y * self.w + x;
                if z < self.depth[i] {
                    let l = b * light[0] + c * light[1] + a * light[2];
                    let new = color.map(|v| (v * l).min(1.0));
                    if solid < 1.0 {
                        self.px[i] = mix(self.px[i], new, solid);
                    } else {
                        self.depth[i] = z;
                        self.px[i] = new;
                    }
                }
            }
        }
    }

    /// A line `thick` pixels wide, where nothing is in front of it.
    fn line(&mut self, a: Vec3, b: Vec3, thick: f32, slack: f32, color: [f32; 3]) {
        let r = (thick / 2.0).max(0.5);
        // Only what is on the picture: from nearby, lines go far beyond it.
        let Some((from, to)) = within(a.truncate(), b.truncate(), Vec2::splat(-r - 1.0), Vec2::new(self.w as f32, self.h as f32) + r + 1.0) else { return };
        let (a, b) = (a.lerp(b, from), a.lerp(b, to));
        let n = (b - a).truncate().length().ceil() as usize + 1;
        for k in 0..=n {
            let p = a.lerp(b, k as f32 / n as f32);
            let (x0, y0) = ((p.x - r).round() as i64, (p.y - r).round() as i64);
            let m = (2.0 * r).round().max(1.0) as i64;
            for y in y0.max(0)..(y0 + m).min(self.h as i64) {
                for x in x0.max(0)..(x0 + m).min(self.w as i64) {
                    let i = y as usize * self.w + x as usize;
                    if p.z <= self.depth[i] + slack {
                        self.px[i] = color;
                    }
                }
            }
        }
    }

    /// Even-odd.
    fn fill(&mut self, polys: &[Vec<Vec2>], color: [f32; 3]) {
        let ys = || polys.iter().flatten().map(|p| p.y);
        let (lo, hi) = (ys().fold(f32::INFINITY, f32::min).max(0.0), ys().fold(f32::NEG_INFINITY, f32::max).min(self.h as f32));
        if lo >= hi {
            return;
        }
        for y in lo as usize..(hi.ceil() as usize).min(self.h) {
            let at = y as f32 + 0.5;
            let mut xs: Vec<f32> = vec![];
            for p in polys {
                for i in 0..p.len() {
                    let (a, b) = (p[i], p[(i + 1) % p.len()]);
                    if (a.y > at) != (b.y > at) {
                        xs.push(a.x + (at - a.y) / (b.y - a.y) * (b.x - a.x));
                    }
                }
            }
            xs.sort_by(f32::total_cmp);
            for c in xs.chunks_exact(2) {
                for x in c[0].round().max(0.0) as usize..(c[1].round().max(0.0) as usize).min(self.w) {
                    self.px[y * self.w + x] = color;
                }
            }
        }
    }

    /// Pixels over what is there, from the upper left.
    fn picture(&mut self, at: Vec2, p: &mendy_document::art::Pixels) {
        for (i, q) in p.rgba.chunks_exact(4).enumerate() {
            let (x, y) = (at.x + (i % p.px[0]) as f32, at.y + (i / p.px[0]) as f32);
            if q[3] == 0 || x < 0.0 || y < 0.0 || x >= self.w as f32 || y >= self.h as f32 {
                continue;
            }
            let to = &mut self.px[y as usize * self.w + x as usize];
            *to = mix(*to, [q[0], q[1], q[2]].map(|v| f32::from(v) / 255.0), f32::from(q[3]) / 255.0);
        }
    }

    fn finish(&self) -> Vec<u8> {
        let (w, h) = (self.w / FINE, self.h / FINE);
        let mut out = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    let sum: f32 = (0..FINE * FINE).map(|k| self.px[(y * FINE + k / FINE) * self.w + x * FINE + k % FINE][c]).sum();
                    out.push((sum / (FINE * FINE) as f32 * 255.0).round().clamp(0.0, 255.0) as u8);
                }
            }
        }
        out
    }
}

/// The stretch of a line inside a box, from 0 at `a` to 1 at `b`.
fn within(a: Vec2, b: Vec2, lo: Vec2, hi: Vec2) -> Option<(f32, f32)> {
    let (d, mut from, mut to) = (b - a, 0.0f32, 1.0f32);
    for i in 0..2 {
        if d[i].abs() < 1e-9 {
            if a[i] < lo[i] || a[i] > hi[i] {
                return None;
            }
            continue;
        }
        let (x, y) = ((lo[i] - a[i]) / d[i], (hi[i] - a[i]) / d[i]);
        from = from.max(x.min(y));
        to = to.min(x.max(y));
    }
    (from <= to).then_some((from, to))
}

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

/// The color of a pen, made lighter: thin lines look so from afar.
fn shade(c: &plot::Rgb, light: f32) -> [f32; 3] {
    mix(c.map(|v| f32::from(v) / 255.0), [1.0; 3], light)
}

/// From where a picture is taken, and what fills it.
#[derive(Clone, Debug, Default)]
pub struct Shot {
    pub view: Quat,
    /// This box, rather than all there is.
    pub area: Option<(DVec3, DVec3)>,
    /// These bodies, rather than all there are.
    pub bodies: Option<Vec<usize>>,
    /// The others are left out.
    pub alone: bool,
}

/// A part or an assembly, seen from somewhere.
pub fn model(cad: &Cad, view: Quat, w: usize, h: usize) -> Vec<u8> {
    draw(cad, &Shot { view, ..Default::default() }, w, h, &[], None)
}

/// The number of a comment, in a red ring around its place.
fn mark(c: &mut Canvas, at: Vec2, number: usize) {
    const RED: [f32; 3] = [0.84, 0.15, 0.15];
    let r = c.w.min(c.h) as f32 / 26.0;
    let ring = |r: f32| -> Vec<Vec2> { (0..40).map(|i| at + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 40.0) * r).collect() };
    c.fill(&[ring(r), ring(r * 0.78)], RED);
    let tag = at + Vec2::new(r * 1.5, -r * 1.5);
    let disk: Vec<Vec2> = (0..40).map(|i| tag + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 40.0) * r).collect();
    c.fill(&[disk], RED);
    let size = r as f64 * 1.1;
    let digits: Vec<Vec<Vec2>> = plot::text_polys(DVec2::ZERO, size, &number.to_string(), 0.0, 0.5).into_iter().map(|p| p.into_iter().map(|q| tag + Vec2::new(q.x as f32, (size * 0.5 - q.y) as f32)).collect()).collect();
    c.fill(&digits, [1.0; 3]);
}

/// The same, with a comment marked, and what it is on in another color.
pub fn marked(cad: &Cad, view: Quat, w: usize, h: usize, on: &[crate::state::Sel], place: Option<(DVec3, usize)>) -> Vec<u8> {
    draw(cad, &Shot { view, ..Default::default() }, w, h, on, place)
}

pub fn draw(cad: &Cad, shot: &Shot, w: usize, h: usize, on: &[crate::state::Sel], place: Option<(DVec3, usize)>) -> Vec<u8> {
    use crate::state::Sel;
    // A face says more than the whole it belongs to.
    let exact = on.iter().any(|s| matches!(s, Sel::Face(_) | Sel::Edge(_)));
    let lit = |f: usize| {
        on.iter().any(|s| match s {
            Sel::Face(i) => *i == f,
            Sel::Body(b) if !exact => cad.out.faces.get(f).is_some_and(|x| x.solid == *b),
            Sel::Comp(c) if !exact => cad.asm.as_ref().is_some_and(|a| cad.out.faces.get(f).is_some_and(|x| a.bodies_of(*c).contains(&x.solid))),
            _ => false,
        })
    };
    let mut c = Canvas::new(w, h, [0.85, 0.89, 0.95], [0.97, 0.98, 0.99]);
    let out = &cad.out;
    let rot = shot.view.inverse();
    let wanted: Option<std::collections::HashSet<usize>> = shot.bodies.as_ref().map(|b| b.iter().copied().collect());
    let shown = |solid: usize| !cad.body_hidden(solid) && (!shot.alone || wanted.as_ref().is_none_or(|w| w.contains(&solid)));
    let mesh = &out.mesh;
    let seen = |f: usize| out.faces.get(f).is_none_or(|f| shown(f.solid));
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let pos: Vec<Vec3> = mesh.positions.iter().map(|p| rot * Vec3::from(*p)).collect();
    let fits = |f: usize| seen(f) && wanted.as_ref().is_none_or(|w| out.faces.get(f).is_some_and(|f| w.contains(&f.solid)));
    for (t, f) in mesh.indices.chunks_exact(3).zip(&mesh.tri_face) {
        if shot.area.is_none() && fits(*f) {
            for i in t {
                lo = lo.min(pos[*i as usize]);
                hi = hi.max(pos[*i as usize]);
            }
        }
    }
    if let Some((a, b)) = shot.area {
        for i in 0..8 {
            let p = rot * DVec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }).as_vec3();
            (lo, hi) = (lo.min(p), hi.max(p));
        }
    }
    // The plans of an assembly belong to the whole of it.
    let plans = if shot.alone { vec![] } else { crate::assembly::plans(cad) };
    let whole = shot.area.is_none() && wanted.is_none();
    for (_, pose, lines) in plans.iter().filter(|_| whole) {
        for p in lines.iter().flat_map(|l| &l.pts) {
            let p = rot * pose.point(*p).as_vec3();
            (lo, hi) = (lo.min(p), hi.max(p));
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        return c.finish();
    }
    let size = (hi - lo).max(Vec3::splat(1e-6));
    let k = (c.w as f32 * 0.84 / size.x).min(c.h as f32 * 0.82 / size.y);
    let (mid, half) = ((lo + hi) / 2.0, Vec2::new(c.w as f32, c.h as f32) / 2.0);
    // Right, down, away.
    let put = |p: Vec3| Vec3::new(half.x + (p.x - mid.x) * k, half.y - (p.y - mid.y) * k, (mid.z - p.z) * k);
    let sun = Vec3::new(-0.35, 0.65, 0.75).normalize();
    let srgb = |l: [f32; 4]| {
        let s = Color::linear_rgb(l[0], l[1], l[2]).to_srgba();
        [s.red, s.green, s.blue]
    };
    // How much of what is behind it a face hides, as the window shows it.
    let solid = |f: usize| {
        let look = cad.looks.of(f).map_or(1.0, |a| 1.0 - a.transparency * 0.95);
        if lit(f) { 1.0 } else if out.faces.get(f).is_some_and(|f| cad.body_see_through(f.solid)) { look.min(0.15) } else if look > 0.99 { 1.0 } else { look }
    };
    let mut clear: Vec<(f32, [Vec3; 3], [f32; 3], [f32; 3], f32)> = vec![];
    for (ti, t) in mesh.indices.chunks_exact(3).enumerate() {
        if !seen(mesh.tri_face[ti]) {
            continue;
        }
        let color = if lit(mesh.tri_face[ti]) { [1.0, 0.62, 0.25] } else { cad.looks.of(mesh.tri_face[ti]).map(|a| a.color).unwrap_or_else(|| cad.tint.get(ti).map_or(cad.doc.color, |t| srgb(*t))) };
        // Lit from both sides: surfaces have no inside.
        let light = [0, 1, 2].map(|i| 0.62 + 0.5 * (rot * Vec3::from(mesh.normals[t[i] as usize])).dot(sun).abs());
        let (p, much) = ([0, 1, 2].map(|i| put(pos[t[i] as usize])), solid(mesh.tri_face[ti]));
        if much < 1.0 {
            clear.push((p[0].z + p[1].z + p[2].z, p, light, color, much));
        } else {
            c.triangle(p, light, color, 1.0);
        }
    }
    // The springs of the motion study, as the window shows them.
    if let Some(s) = cad.springs.as_ref().filter(|_| cad.asm.is_some() && cad.sketch.is_none()) {
        let steel = crate::assembly::SPRING_STEEL;
        for t in s.indices.chunks_exact(3) {
            let color = cad.spring_colors.get(t[0] as usize).map_or(steel, |c| [c[0], c[1], c[2]]);
            let light = [0, 1, 2].map(|i| 0.62 + 0.5 * (rot * Vec3::from(s.normals[t[i] as usize])).dot(sun).abs());
            c.triangle([0, 1, 2].map(|i| put(rot * Vec3::from(s.positions[t[i] as usize]))), light, color, 1.0);
        }
    }
    for (_, pose, lines) in &plans {
        for l in lines.iter() {
            let pts: Vec<Vec3> = l.pts.iter().map(|p| put(rot * pose.point(*p).as_vec3())).collect();
            for w in pts.windows(2) {
                c.line(w[0], w[1], 1.6, 0.5, [0.45, 0.45, 0.47]);
            }
        }
    }
    // Bodies seen through: over the rest, the farthest first.
    let glass: std::collections::HashSet<usize> = if clear.is_empty() { Default::default() } else { out.faces.iter().enumerate().filter(|f| solid(f.0) < 1.0).map(|f| f.1.solid).collect() };
    clear.sort_by(|a, b| b.0.total_cmp(&a.0));
    let edges = out.edges.iter().enumerate().filter(|e| e.1.solid != usize::MAX && shown(e.1.solid));
    let (behind, front): (Vec<_>, Vec<_>) = edges.partition(|e| !glass.contains(&e.1.solid));
    for (over, set) in [(false, behind), (true, front)] {
        if over {
            for (_, p, light, color, much) in &clear {
                c.triangle(*p, *light, *color, *much);
            }
        }
        for (i, e) in set {
            let lit = on.contains(&Sel::Edge(i));
            let pts: Vec<Vec3> = e.points.iter().map(|p| put(rot * p.as_vec3())).collect();
            for w in pts.windows(2) {
                if lit {
                    c.line(w[0], w[1], 7.0, 1e6, [0.95, 0.4, 0.0]);
                } else {
                    c.line(w[0], w[1], 2.0, 1.5, if over { [0.42, 0.46, 0.52] } else { [0.13, 0.15, 0.19] });
                }
            }
        }
    }
    if let Some((p, n)) = place {
        let q = put(rot * p.as_vec3());
        mark(&mut c, Vec2::new(q.x, q.y), n);
    }
    c.finish()
}

/// A drawing: its sheet on a table.
pub fn sheet(page: &plot::Page, w: usize, h: usize) -> Vec<u8> {
    sheet_marked(page, w, h, None)
}

pub fn sheet_marked(page: &plot::Page, w: usize, h: usize, place: Option<(DVec2, usize)>) -> Vec<u8> {
    let mut c = Canvas::new(w, h, [0.80, 0.83, 0.88], [0.86, 0.88, 0.92]);
    let k = (c.w as f64 * 0.92 / page.size.x).min(c.h as f64 * 0.9 / page.size.y);
    let mid = DVec2::new(c.w as f64, c.h as f64) / 2.0;
    let put = |p: &DVec2| Vec2::new((mid.x + (p.x - page.size.x / 2.0) * k) as f32, (mid.y - (p.y - page.size.y / 2.0) * k) as f32);
    let s = page.size;
    let paper: Vec<Vec2> = [DVec2::ZERO, DVec2::new(s.x, 0.0), s, DVec2::new(0.0, s.y)].iter().map(put).collect();
    c.fill(&[paper.iter().map(|p| *p + Vec2::splat(5.0)).collect()], [0.70, 0.73, 0.79]);
    c.fill(&[paper], [1.0; 3]);
    for p in &page.prims {
        match p {
            Prim::Line { pts, width, color, .. } => {
                for w in pts.windows(2) {
                    c.line(put(&w[0]).extend(0.0), put(&w[1]).extend(0.0), ((*width * k) as f32).max(1.0), 1.0, shade(color, if *width < 0.3 { 0.45 } else { 0.0 }));
                }
            }
            Prim::Fill { polys, color } => {
                let v: Vec<Vec<Vec2>> = polys.iter().map(|p| p.iter().map(put).collect()).collect();
                c.fill(&v, shade(color, 0.0));
            }
            Prim::Picture { at, size, art } => {
                let (a, b) = (put(&DVec2::new(at.x, at.y + size.y)), put(&DVec2::new(at.x + size.x, at.y)));
                let (w, h) = ((b.x - a.x).round().max(1.0) as usize, (b.y - a.y).round().max(1.0) as usize);
                c.picture(a.round(), &art.pixels(w, h));
            }
            Prim::Text { at, height, text, angle, align, color } => {
                let v: Vec<Vec<Vec2>> = plot::text_polys(*at, *height, text, *angle, *align).iter().map(|p| p.iter().map(put).collect()).collect();
                c.fill(&v, shade(color, 0.25));
            }
        }
    }
    if let Some((q, n)) = place {
        let q = put(&q);
        mark(&mut c, q, n);
    }
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each pixel of the box looked at, as the rows were before.
    fn plain(c: &mut Canvas, p: [Vec3; 3], solid: f32) {
        let area = (p[1] - p[0]).truncate().perp_dot((p[2] - p[0]).truncate());
        if area.abs() < 1e-6 {
            return;
        }
        let (beside, slack) = if solid < 1.0 { (Vec2::new(0.0137, 0.0071), 0.0) } else { (Vec2::ZERO, 1e-4) };
        for i in 0..c.w * c.h {
            let q = Vec2::new((i % c.w) as f32 + 0.5, (i / c.w) as f32 + 0.5) + beside;
            let b = (p[2] - p[1]).truncate().perp_dot(q - p[1].truncate()) / area;
            let d = (p[0] - p[2]).truncate().perp_dot(q - p[2].truncate()) / area;
            let a = 1.0 - b - d;
            let z = b * p[0].z + d * p[1].z + a * p[2].z;
            if b < -slack || d < -slack || a < -slack || z >= c.depth[i] {
                continue;
            }
            if solid < 1.0 {
                c.px[i] = mix(c.px[i], [0.5; 3], solid);
            } else {
                (c.depth[i], c.px[i]) = (z, [0.5; 3]);
            }
        }
    }

    #[test]
    fn long_triangles_paint_the_same_pixels() {
        let mut seed = 7u32;
        let mut next = |to: f32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * to
        };
        for n in 0..600 {
            let mut one = Canvas::new(60, 45, [0.0; 3], [0.0; 3]);
            let (w, h) = (one.w as f32, one.h as f32);
            let mut two = Canvas { w: one.w, h: one.h, px: one.px.clone(), depth: one.depth.clone() };
            // Some far beyond the picture, some thin, some with level edges.
            let mut at = |k: f32| Vec3::new(next(w * k) - w * (k - 1.0) / 2.0, next(h * k) - h * (k - 1.0) / 2.0, next(9.0));
            let k = [1.0, 1.5, 40.0][n % 3];
            let (a, b) = (at(k), at(k));
            let c = match n % 4 {
                0 => a.lerp(b, 0.4) + Vec3::new(0.7, -0.4, 0.0),
                1 => Vec3::new(b.x + 20.0, a.y, 1.0),
                2 => b + Vec3::new(1.5, 0.3, 0.2),
                _ => at(k),
            };
            for solid in [1.0, 0.4] {
                one.triangle([a, b, c], [1.0; 3], [0.5; 3], solid);
                plain(&mut two, [a, b, c], solid);
            }
            let odd = (0..one.px.len()).filter(|i| (0..3).any(|k| (one.px[*i][k] - two.px[*i][k]).abs() > 1e-5) || one.depth[*i] != two.depth[*i]).count();
            assert_eq!(odd, 0, "{n}: {a} {b} {c}");
        }
    }

    #[test]
    fn kinds_and_rows() {
        let v = parse(r#"[["/a/x.mendy",1.0],["/a/y.mendyasm",2.0],["/a/z.mendydrw",3.0],["/a/w.txt",4.0]]"#);
        assert_eq!(v.iter().map(|e| e.kind).collect::<Vec<_>>(), [Kind::Part, Kind::Assembly, Kind::Drawing]);
        assert_eq!((v[0].name().as_str(), v[0].folder().as_str()), ("x", "a"));
        assert!(parse("nonsense").is_empty());
        assert_eq!(ago(now() - 7300.0), "2 hours ago");
        assert_eq!(ago(now() - 61.0), "1 minute ago");
    }

    /// A triangle in front of another hides it, and lines behind both.
    #[test]
    fn nearest_wins() {
        let mut c = Canvas::new(W, H, [1.0; 3], [1.0; 3]);
        let tri = |z: f32| [Vec3::new(10.0, 10.0, z), Vec3::new(400.0, 10.0, z), Vec3::new(10.0, 300.0, z)];
        c.triangle(tri(1.0), [1.0; 3], [1.0, 0.0, 0.0], 1.0);
        c.triangle(tri(5.0), [1.0; 3], [0.0, 1.0, 0.0], 1.0);
        c.line(Vec3::new(20.0, 50.0, 9.0), Vec3::new(100.0, 50.0, 9.0), 2.0, 1.0, [0.0; 3]);
        assert_eq!(c.px[50 * c.w + 50], [1.0, 0.0, 0.0]);
        c.fill(&[vec![Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0), Vec2::new(40.0, 40.0), Vec2::new(0.0, 40.0)]], [0.0, 0.0, 1.0]);
        assert_eq!(c.px[20 * c.w + 20], [0.0, 0.0, 1.0]);
        assert_eq!(c.finish().len(), W * H * 3);
    }
}
