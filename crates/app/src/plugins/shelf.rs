//! The Design Library: folders of the user's own parts and assemblies, in
//! the pane of the plugins' libraries. Its folders are the groups and what is
//! in them the items; nothing has to be written for it. A file is dragged
//! into the assembly, or clicked and then put down: its first port goes
//! against the port it is dropped on; without one it stands upright on the
//! face, Y as it was drawn out of it and its lowest point on it.
//!
//! The folders are read on a thread, as they may be on a server. What is
//! known of a file (its configurations and properties, which are searched) is
//! kept beside the preferences, so that only new and changed ones are read.
//! Its picture is the one the file carries; for one that has none it is made
//! once, and kept there too. The files themselves are never written to.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use bevy::math::{DQuat, DVec3};
use bevy_egui::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, pos2, vec2};
use mendy_document::config::Prop;
use mendy_document::files;
use serde::{Deserialize, Serialize};

use super::{library, points};
use crate::icons::{Badge, Icon, icon_button, paint};
use crate::state::Cad;

/// Its name where a plugin's would be: no plugin can have it.
pub(super) const OWN: &str = " design library";
pub const TITLE: &str = "Design Library";
pub const ICON: Icon = Icon::Badged(&Icon::Folder, Badge::Part);

/// No folder deeper than this, and no more files than these: a whole disk
/// given by mistake does not hold anything up.
const DEEP: usize = 12;
const MOST: usize = 20_000;
/// The side of a picture as it is kept in memory.
const PX: usize = 64;

/// What is known of a file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Known {
    /// When it was changed, and its size: with others it is read again.
    time: u64,
    size: u64,
    about: String,
    /// All its properties, in lower case, to search in.
    words: String,
    configs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct File {
    path: PathBuf,
    name: String,
    assembly: bool,
    known: Known,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Folder {
    path: PathBuf,
    name: String,
    folders: Vec<Folder>,
    files: Vec<File>,
    /// Not there now: moved, or on a server that is not reached.
    missing: bool,
}

impl Folder {
    fn all<'a>(&'a self, out: &mut Vec<&'a File>) {
        out.extend(&self.files);
        self.folders.iter().for_each(|f| f.all(out));
    }
}

/// Kept between runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    places: Vec<PathBuf>,
    /// Folders that came with Mendy and were taken out, by their names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    out: Vec<String>,
}

/// The folders that came with Mendy, as its plugins did: parts to begin with.
fn came() -> Vec<PathBuf> {
    if cfg!(test) || crate::platform::WEB {
        return vec![];
    }
    let mut at = vec![];
    if let Some(bin) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        // Beside the program; installed on Linux; in the folder of a Mac's.
        at.extend(["library", "../lib/mendy-cad/library", "../Resources/library"].map(|d| bin.join(d)));
    }
    if cfg!(debug_assertions) {
        at.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library"));
    }
    let Some(d) = at.into_iter().find(|d| d.is_dir()) else { return vec![] };
    // (Without the dots; Windows would put \\\\?\\ before it, and needs it not.)
    let d = if cfg!(windows) { d } else { d.canonicalize().unwrap_or(d) };
    let mut v: Vec<PathBuf> = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v
}

/// The name of a folder.
fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// All that is read: the folders of the user, then those that came.
fn all_places(k: &Kept) -> Vec<PathBuf> {
    let more = came().into_iter().filter(|p| !k.places.contains(p) && !k.out.contains(&name_of(p)));
    k.places.iter().cloned().chain(more).collect()
}

type Picture = Option<(Vec<u8>, [usize; 2])>;

#[derive(Default)]
struct Shelf {
    read: bool,
    kept: Kept,
    tree: Vec<Folder>,
    /// The folders being read, and where they come from when they are.
    reading: Option<Receiver<(Vec<Folder>, bool)>>,
    /// Some were left out: there are more than [`MOST`].
    more: bool,
    /// Pictures that were asked for, by file and time.
    asked: HashSet<(PathBuf, u64)>,
    wanted: Option<Sender<(PathBuf, u64)>>,
    made: Option<Receiver<(PathBuf, u64, Picture)>>,
    pictures: HashMap<PathBuf, (u64, Option<egui::TextureHandle>)>,
    /// A file with several configurations, dropped: which one goes in.
    choose: Option<Choose>,
}

struct Choose {
    path: PathBuf,
    spot: points::Spot,
    configs: Vec<String>,
    at: usize,
}

static SHELF: Mutex<Option<Shelf>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Shelf) -> R) -> R {
    let mut g = SHELF.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(|| {
        let text = place("library.json").and_then(|p| std::fs::read_to_string(p).ok());
        Shelf { kept: text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(), ..Shelf::default() }
    }))
}

fn place(name: &str) -> Option<PathBuf> {
    Some(crate::recent::dir()?.join(name))
}

/// Whole or not at all: a crash must not leave half a list.
fn store<T: Serialize>(name: &str, v: &T) {
    let (Some(p), Ok(text)) = (place(name), serde_json::to_string(v)) else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let part = p.with_extension("part");
    if std::fs::write(&part, text).is_ok() {
        let _ = std::fs::rename(&part, &p);
    }
}

// ---- Reading the folders ----

/// What is looked for in a file, of all that is in it.
#[derive(Default, Deserialize)]
struct Light {
    #[serde(default)]
    props: Vec<Prop>,
    #[serde(default)]
    configs: LightConfigs,
}

#[derive(Default, Deserialize)]
struct LightConfigs {
    #[serde(default)]
    list: Vec<Named>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

fn look(path: &Path, time: u64, size: u64) -> Known {
    let l: Light = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let about = l.props.iter().find(|p| p.name.eq_ignore_ascii_case("description")).map(|p| p.value.trim().to_string()).unwrap_or_default();
    let words = l.props.iter().filter(|p| !p.value.trim().is_empty()).map(|p| format!("{} {}", p.name, p.value).to_lowercase()).collect::<Vec<_>>().join("\n");
    Known { time, size, about, words, configs: l.configs.list.into_iter().map(|c| c.name).collect() }
}

struct Reader {
    old: HashMap<PathBuf, Known>,
    new: HashMap<PathBuf, Known>,
    /// Folders gone into, by what they are on the disk: a link back up does
    /// not go round for ever.
    seen: HashSet<PathBuf>,
    more: bool,
}

impl Reader {
    fn folder(&mut self, path: &Path, deep: usize) -> Folder {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let mut f = Folder { path: path.to_path_buf(), name, ..Folder::default() };
        let Ok(list) = std::fs::read_dir(path) else {
            f.missing = true;
            return f;
        };
        if deep > DEEP || !self.seen.insert(std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())) {
            return f;
        }
        for e in list.flatten() {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            if name.starts_with(['.', '~', '$']) {
                continue;
            }
            // (Through links.)
            let Ok(m) = std::fs::metadata(&p) else { continue };
            if m.is_dir() {
                let sub = self.folder(&p, deep + 1);
                if !sub.folders.is_empty() || !sub.files.is_empty() {
                    f.folders.push(sub);
                }
                continue;
            }
            let assembly = match files::kind(&name) {
                Some(files::Kind::Part) => false,
                Some(files::Kind::Assembly) => true,
                _ => continue,
            };
            if self.new.len() >= MOST {
                self.more = true;
                break;
            }
            let time = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
            let known = match self.old.remove(&p).filter(|k| k.time == time && k.size == m.len()) {
                Some(k) => k,
                None => look(&p, time, m.len()),
            };
            self.new.insert(p.clone(), known.clone());
            f.files.push(File { name: files::stem(&name).to_string(), path: p, assembly, known });
        }
        f.folders.sort_by_cached_key(|f| natural(&f.name));
        f.files.sort_by_cached_key(|f| natural(&f.name));
        f
    }
}

/// M8 before M10.
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = vec![];
    let mut digits = String::new();
    let mut text = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_digit() && digits.len() < 18 {
            if !text.is_empty() {
                out.push((u64::MAX, std::mem::take(&mut text)));
            }
            digits.push(c);
        } else {
            if !digits.is_empty() {
                out.push((digits.parse().unwrap_or(0), String::new()));
                digits.clear();
            }
            text.push(c);
        }
    }
    if !digits.is_empty() {
        out.push((digits.parse().unwrap_or(0), String::new()));
    }
    if !text.is_empty() {
        out.push((u64::MAX, text));
    }
    out
}

fn read(places: &[PathBuf]) -> (Vec<Folder>, bool) {
    let old = place("library-index.json").and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut r = Reader { old, new: HashMap::new(), seen: HashSet::new(), more: false };
    let tree: Vec<Folder> = places.iter().map(|p| r.folder(p, 0)).collect();
    // A server that is away now: what was known of it is kept.
    let away: Vec<&PathBuf> = tree.iter().filter(|f| f.missing).map(|f| &f.path).collect();
    for (p, k) in r.old {
        if away.iter().any(|a| p.starts_with(a)) {
            r.new.insert(p, k);
        }
    }
    store("library-index.json", &r.new);
    (tree, r.more)
}

/// Read the folders again.
fn refresh(s: &mut Shelf) {
    s.read = true;
    let (tx, rx) = channel();
    let places = all_places(&s.kept);
    s.reading = Some(rx);
    std::thread::spawn(move || {
        let _ = tx.send(read(&places));
        crate::platform::wake();
    });
}

fn poll(s: &mut Shelf) {
    if !s.read {
        refresh(s);
    }
    if let Some(Ok((tree, more))) = s.reading.as_ref().map(|r| r.try_recv()) {
        (s.tree, s.more, s.reading) = (tree, more, None);
    }
}

/// A folder more in the library.
fn add(s: &mut Shelf, path: PathBuf) -> Result<(), String> {
    let path = std::path::absolute(&path).unwrap_or(path);
    if s.kept.places.contains(&path) {
        return Err(format!("{} is in the library already.", path.display()));
    }
    // (One that came with Mendy and was taken out comes back.)
    if came().contains(&path) {
        s.kept.out.retain(|n| *n != name_of(&path));
    } else {
        s.kept.places.push(path);
    }
    store("library.json", &s.kept);
    refresh(s);
    Ok(())
}

// ---- Pictures ----

fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut bits, mut n) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for c in text.iter().filter(|c| **c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// The picture a file carries on its second line, made small.
fn picture_in(path: &Path) -> Picture {
    let mut r = std::io::BufReader::new(std::fs::File::open(path).ok()?).take(4 << 20);
    let (mut first, mut line) = (vec![], vec![]);
    r.read_until(b'\n', &mut first).ok()?;
    if first.trim_ascii() != b"{" {
        return None;
    }
    r.read_until(b'\n', &mut line).ok()?;
    let rest = line.trim_ascii().strip_prefix(b"\"preview\": \"")?;
    small(&rest[..rest.iter().position(|c| *c == b'"')?])
}

/// A PNG, in base64, made small.
fn small(png: &[u8]) -> Picture {
    let (data, [w, h]) = crate::home::decode(&base64(png)?)?;
    let k = (w.max(h) / PX).max(1);
    let (nw, nh) = (w / k, h / k);
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let sum: usize = (0..k * k).map(|i| data[((y * k + i / k) * w + x * k + i % k) * 4 + c] as usize).sum();
                out.push((sum / (k * k)) as u8);
            }
        }
    }
    Some((out, [nw, nh]))
}

/// The pixels of a picture in a file, made small.
#[cfg(test)]
pub fn pixels_for_tests(png: &str) -> Option<Vec<u8>> {
    small(png.as_bytes()).map(|p| p.0)
}

/// Where the picture that was made for a file is kept, by its path.
fn made_for(path: &Path) -> Option<PathBuf> {
    // FNV-1a: the same in every version of the program.
    let hash = path.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    place(&format!("library-pictures/{hash:016x}.rgba"))
}

/// A picture made before, of the file as it is now. Some(None): none could
/// be made, and it is not tried each time.
fn kept_picture(path: &Path, time: u64) -> Option<Picture> {
    let b = std::fs::read(made_for(path)?).ok()?;
    let (head, data) = b.split_at_checked(24)?;
    let n = |i: usize| u64::from_le_bytes(head[i * 8..i * 8 + 8].try_into().unwrap_or_default());
    let size = [n(1) as usize, n(2) as usize];
    (n(0) == time && size[0] <= PX * 2 && size[1] <= PX * 2 && data.len() == size[0] * size[1] * 4).then(|| (!data.is_empty()).then(|| (data.to_vec(), size)))
}

/// The picture of a file that carries none: it is opened for that alone.
fn make_picture(path: &Path, time: u64) -> Picture {
    #[cfg(not(target_arch = "wasm32"))]
    let p = std::panic::catch_unwind(|| crate::preview::of_file(path)).ok().flatten().and_then(|b| small(b.as_bytes()));
    #[cfg(target_arch = "wasm32")]
    let p: Picture = None;
    if let Some(f) = made_for(path) {
        let (data, size) = p.clone().unwrap_or_default();
        let mut b: Vec<u8> = [time, size[0] as u64, size[1] as u64].iter().flat_map(|n| n.to_le_bytes()).collect();
        b.extend(data);
        let _ = f.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(f, b);
    }
    p
}

/// The picture of a file, when it is there; else it is asked for.
fn picture(s: &mut Shelf, ctx: &egui::Context, f: &File) -> Option<egui::TextureHandle> {
    while let Some(Ok((p, time, data))) = s.made.as_ref().map(|r| r.try_recv()) {
        let t = data.map(|(d, size)| ctx.load_texture(p.to_string_lossy(), egui::ColorImage::from_rgba_unmultiplied(size, &d), egui::TextureOptions::LINEAR));
        s.pictures.insert(p, (time, t));
    }
    let time = f.known.time;
    if s.asked.insert((f.path.clone(), time)) {
        if s.wanted.is_none() {
            let ((tx, todo), (done, rx), (slow, slowly)) = (channel::<(PathBuf, u64)>(), channel(), channel::<(PathBuf, u64)>());
            // Those that have to be made do not keep the others waiting.
            let late = done.clone();
            std::thread::spawn(move || {
                for (p, time) in slowly {
                    let data = make_picture(&p, time);
                    if late.send((p, time, data)).is_err() {
                        return;
                    }
                    crate::platform::wake();
                }
            });
            std::thread::spawn(move || {
                for (p, time) in todo {
                    let data = match picture_in(&p) {
                        None => match kept_picture(&p, time) {
                            Some(d) => d,
                            None => {
                                let _ = slow.send((p, time));
                                continue;
                            }
                        },
                        d => d,
                    };
                    if done.send((p, time, data)).is_err() {
                        return;
                    }
                    crate::platform::wake();
                }
            });
            (s.wanted, s.made) = (Some(tx), Some(rx));
        }
        if let Some(w) = &s.wanted {
            let _ = w.send((f.path.clone(), time));
        }
    }
    s.pictures.get(&f.path).and_then(|p| p.1.clone())
}

/// The picture of a file, or what it is, drawn in a square.
fn draw(s: &mut Shelf, ui: &egui::Ui, f: &File, r: Rect) {
    match picture(s, ui.ctx(), f) {
        Some(t) => egui::Image::new(&t).corner_radius(3).paint_at(ui, r),
        None => paint(ui.painter(), r.shrink(r.width() * 0.15), if f.assembly { Icon::Assembly } else { Icon::Part }, true),
    }
}

/// The same for a file by its path: what is dragged.
pub(super) fn draw_path(ui: &egui::Ui, path: &str, r: Rect) {
    let path = Path::new(path);
    let assembly = files::kind(path) == Some(files::Kind::Assembly);
    with(|s| match s.pictures.get(path).and_then(|p| p.1.clone()) {
        Some(t) => egui::Image::new(&t).paint_at(ui, r),
        None => paint(ui.painter(), r, if assembly { Icon::Assembly } else { Icon::Part }, true),
    });
}

// ---- The pane ----

/// Opens or closes the Design Library.
pub fn toggle() {
    if library::any_open() {
        library::close();
        return;
    }
    library::show(OWN);
    if !crate::platform::WEB {
        // What was changed in the folders meanwhile.
        with(refresh);
    }
}

/// Every word of a search is somewhere in these.
pub(super) fn found(search: &str, of: &[&str]) -> bool {
    search.to_lowercase().split_whitespace().all(|w| of.iter().any(|t| t.to_lowercase().contains(w)))
}

fn matches(f: &File, search: &str) -> bool {
    found(search, &[&f.name, &f.known.words])
}

/// The box to search in, and whether there is something in it.
pub(super) fn search_box(ui: &mut egui::Ui, text: &mut String) -> bool {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
        let ink = egui::Stroke::new(1.3, Color32::from_rgb(90, 96, 108));
        let m = pos2(r.left() + 6.0, r.center().y - 1.0);
        ui.painter().circle_stroke(m, 4.0, ink);
        ui.painter().line_segment([m + vec2(2.9, 2.9), m + vec2(6.0, 6.0)], ink);
        let clear = !text.is_empty();
        ui.add(egui::TextEdit::singleline(text).desired_width(ui.available_width() - if clear { 26.0 } else { 4.0 }).hint_text("Search"));
        if clear && ui.small_button("x").on_hover_text("Clear").clicked() {
            text.clear();
        }
    });
    !text.trim().is_empty()
}

/// What was done in the pane.
enum Did {
    Take(PathBuf, String, bool),
    Open(PathBuf),
    Show(PathBuf),
    Remove(PathBuf),
}

/// Has the user put folders in it?
pub(super) fn any() -> bool {
    with(|s| !s.kept.places.is_empty())
}

/// Asks for a folder to add.
fn pick(cad: &mut Cad) {
    if let Some(p) = crate::platform::pick_folder() {
        if let Err(e) = with(|s| add(s, p)) {
            cad.set_status(e);
        }
    }
}

/// Its buttons in the title of the pane, from the right.
pub(super) fn buttons(ui: &mut egui::Ui, cad: &mut Cad) {
    let ready = with(|s| s.reading.is_none());
    if icon_button(ui, Icon::Rebuild, 16.0, None, false, ready, "Refresh: read the folders again").clicked() {
        with(refresh);
    }
    if icon_button(ui, Icon::Badged(&Icon::Folder, Badge::Plus), 16.0, None, false, true, "Add File Location: a folder of your own parts, also on a server").clicked() {
        pick(cad);
    }
}

/// The folders, each a place in the pane.
pub(super) fn places(ui: &mut egui::Ui, cad: &mut Cad) {
    let mut did = None;
    let mut asked = false;
    with(|s| {
        poll(s);
        if s.kept.places.is_empty() {
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.set_max_width(ui.available_width() - 24.0);
                ui.label(RichText::new("Your own parts, ready to drag too").strong());
                ui.label(RichText::new("Add a folder: its subfolders become the groups.").weak().small());
                ui.add_space(2.0);
                asked = ui.button("Add File Location...").clicked();
            });
            ui.add_space(10.0);
        }
        let tree = std::mem::take(&mut s.tree);
        if tree.is_empty() && s.reading.is_some() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.spinner();
                ui.label("Reading the folders");
            });
        }
        for f in &tree {
            let title = if f.missing { format!("{} (not found)", f.name) } else { f.name.clone() };
            let head = library::place(ui, &f.path.to_string_lossy(), !f.missing && s.kept.places.contains(&f.path), |ui, r| paint(ui.painter(), r, Icon::Folder, !f.missing), &title, |ui| inside(ui, s, f, &mut did));
            menu(head, f, true, &mut did);
        }
        if s.more {
            ui.label(RichText::new(format!("Only the first {MOST} files are shown.")).weak().small());
        }
        // (Not over what came in meanwhile: that is taken in poll.)
        s.tree = tree;
    });
    if asked {
        pick(cad);
    }
    act(cad, did);
}

/// The files a search finds; whether there are any.
pub(super) fn hits(ui: &mut egui::Ui, cad: &mut Cad, search: &str) -> bool {
    let mut did = None;
    let any = with(|s| {
        poll(s);
        let tree = std::mem::take(&mut s.tree);
        let mut all = vec![];
        tree.iter().for_each(|f| f.all(&mut all));
        all.retain(|f| matches(f, search));
        all.iter().for_each(|f| row(ui, s, f, &mut did));
        let any = !all.is_empty();
        s.tree = tree;
        any
    });
    act(cad, did);
    any
}

fn act(cad: &mut Cad, did: Option<Did>) {
    match did {
        None => {}
        Some(Did::Open(p)) => crate::bodies::open_source(cad, p),
        Some(Did::Show(p)) => crate::platform::show_folder(&p),
        Some(Did::Remove(p)) => with(|s| {
            if !s.kept.places.contains(&p) {
                s.kept.out.push(name_of(&p));
            }
            s.kept.places.retain(|q| *q != p);
            s.tree.retain(|f| f.path != p);
            store("library.json", &s.kept);
        }),
        Some(Did::Take(p, name, dragged)) => library::take_file(cad, &p, &name, dragged),
    }
}

/// The menu of a folder; one of the library itself can be taken out.
fn menu(head: egui::Response, f: &Folder, top: bool, did: &mut Option<Did>) {
    head.on_hover_text(f.path.display().to_string()).context_menu(|ui| {
        if ui.button("Open Folder").clicked() {
            *did = Some(Did::Show(f.path.clone()));
            ui.close();
        }
        if top && ui.button("Remove from Library").on_hover_text("The folder and its files stay as they are.").clicked() {
            *did = Some(Did::Remove(f.path.clone()));
            ui.close();
        }
    });
}

fn inside(ui: &mut egui::Ui, s: &mut Shelf, f: &Folder, did: &mut Option<Did>) {
    f.folders.iter().for_each(|x| folder(ui, s, x, did));
    f.files.iter().for_each(|x| row(ui, s, x, did));
    if f.folders.is_empty() && f.files.is_empty() && !f.missing {
        ui.label(RichText::new("   No parts or assemblies").weak().small());
    }
}

fn folder(ui: &mut egui::Ui, s: &mut Shelf, f: &Folder, did: &mut Option<Did>) {
    let id = ui.make_persistent_id(("design_library", &f.path));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let mut flip = false;
    let head = ui.horizontal(|ui| {
        state.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
        let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
        paint(ui.painter(), r, Icon::Folder, true);
        let label = ui.add(egui::Label::new(&f.name).truncate().selectable(false).sense(Sense::click()));
        flip = label.clicked();
        label
    });
    menu(head.inner, f, false, did);
    if flip {
        state.toggle(ui);
    }
    state.show_body_indented(&head.response, ui, |ui| inside(ui, s, f, did));
    state.store(ui.ctx());
}

fn row(ui: &mut egui::Ui, s: &mut Shelf, f: &File, did: &mut Option<Did>) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click_and_drag());
    if !ui.is_rect_visible(r) {
        return;
    }
    let held = library::holds(&f.path);
    if held || resp.hovered() {
        ui.painter().rect_filled(r, 2.0, if held { Color32::from_rgb(214, 230, 248) } else { Color32::from_rgb(232, 241, 251) });
    }
    draw(s, ui, f, Rect::from_center_size(pos2(r.left() + 25.0, r.center().y), vec2(42.0, 42.0)));
    let about = match f.known.configs.len() {
        0 | 1 => f.known.about.clone(),
        n if f.known.about.is_empty() => format!("{n} configurations"),
        n => format!("{} · {n} configurations", f.known.about),
    };
    let text = ui.painter_at(r);
    let up = if about.is_empty() { 0.0 } else { 7.0 };
    text.text(pos2(r.left() + 52.0, r.center().y - up), Align2::LEFT_CENTER, &f.name, FontId::proportional(12.5), Color32::from_rgb(30, 34, 42));
    if !about.is_empty() {
        text.text(pos2(r.left() + 52.0, r.center().y + 8.0), Align2::LEFT_CENTER, &about, FontId::proportional(10.5), Color32::from_rgb(110, 116, 128));
    }
    if resp.drag_started() || resp.clicked() {
        *did = Some(Did::Take(f.path.clone(), f.name.clone(), resp.drag_started()));
    }
    resp.on_hover_text(f.path.display().to_string()).context_menu(|ui| {
        if ui.button(if f.assembly { "Open Assembly" } else { "Open Part" }).clicked() {
            *did = Some(Did::Open(f.path.clone()));
            ui.close();
        }
        if let Some(d) = f.path.parent().filter(|_| ui.button("Open Folder").clicked()) {
            *did = Some(Did::Show(d.to_path_buf()));
            ui.close();
        }
    });
}

// ---- Into the assembly ----

/// A file dropped at a place. With several configurations it is asked which.
pub(super) fn dropped(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, path: &Path, s: points::Spot) {
    let m = std::fs::metadata(path).ok();
    let configs = m.map_or(vec![], |m| look(path, 0, m.len()).configs);
    if configs.len() > 1 {
        with(|x| x.choose = Some(Choose { path: path.to_path_buf(), spot: s, configs, at: 0 }));
        return;
    }
    if let Err(e) = put(cad, kernel, path, None, &s) {
        cad.set_status(e);
    }
}

thread_local! {
    static CHOSEN: std::cell::RefCell<Option<Choose>> = const { std::cell::RefCell::new(None) };
}

/// Select a Configuration.
pub fn window(ctx: &egui::Context, cad: &Cad) {
    if crate::platform::WEB {
        return;
    }
    let Some(mut c) = with(|s| s.choose.take()) else { return };
    if cad.home || !cad.in_assembly() {
        return;
    }
    let (mut ok, mut cancel) = (false, ctx.input(|i| i.key_pressed(egui::Key::Escape)));
    egui::Window::new("Select a Configuration").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.label(RichText::new(files::stem(&c.path.file_name().unwrap_or_default().to_string_lossy())).strong());
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            ui.set_min_width(240.0);
            for (n, name) in c.configs.iter().enumerate() {
                let r = ui.selectable_label(c.at == n, name);
                if r.clicked() || r.double_clicked() {
                    c.at = n;
                }
                ok |= r.double_clicked();
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ok |= ui.button("OK").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter));
            cancel |= ui.button("Cancel").clicked();
        });
    });
    if ok {
        CHOSEN.with(|x| *x.borrow_mut() = Some(c));
        ctx.request_repaint();
    } else if !cancel {
        with(|s| s.choose = Some(c));
    }
}

/// The configuration that was chosen goes in.
pub(super) fn system(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel) {
    let Some(c) = CHOSEN.with(|x| x.borrow_mut().take()) else { return };
    if let Err(e) = put(cad, kernel, &c.path, c.configs.get(c.at).map(String::as_str), &c.spot) {
        cad.set_status(e);
    }
}

/// A part or an assembly put down: its first port against the spot, or its
/// origin with Y out of it; on a face it rests with its lowest point. The
/// name of the component.
pub fn put(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, path: &Path, config: Option<&str>, s: &points::Spot) -> Result<String, String> {
    use crate::platform::{Opened, Pick};
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (at, q, port) = library::stand(&text, s, DVec3::Y);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    cad.set_status("");
    crate::assembly::inserted(cad, Opened { pick: Pick::Component, name, path: Some(path.to_path_buf()), text: Ok(text), bytes: None });
    if cad.insert_next.is_none() {
        return Err(cad.status.clone());
    }
    let made = crate::assembly::place_inserted_at(cad, kernel, &[(Some(at), Some(q))], None);
    cad.needs_rebuild = true;
    let id = *made.first().ok_or("It could not be inserted.")?;
    let asm = cad.asm.as_mut().ok_or("No assembly is open.")?;
    let low = asm.a.comp(id).and_then(|c| asm.shape(c.part)).and_then(|o| o.bbox).map(|b| b.0.y);
    let a = &mut asm.a;
    if let (true, Some(low), Some(c)) = (!port && s.kind == "face", low, a.comp_mut(id)) {
        c.pose.t -= q * DVec3::Y * low;
    }
    // (One step to undo with the above.)
    if let Some(c) = config {
        a.set_config(id, c)?;
    }
    Ok(a.comp_name(id))
}

// ---- For the AI ----

/// The files a search finds, by their name, folder and properties.
pub fn list(search: &str) -> serde_json::Value {
    if crate::platform::WEB {
        return serde_json::json!([]);
    }
    // (Read here, if the pane was not open: it is asked once.)
    let tree = with(|s| {
        if !s.read || s.reading.is_some() {
            (s.tree, s.more) = read(&all_places(&s.kept));
            (s.read, s.reading) = (true, None);
        }
        s.tree.clone()
    });
    let mut all = vec![];
    tree.iter().for_each(|f| f.all(&mut all));
    let hits = all.iter().filter(|f| found(search, &[&f.path.to_string_lossy(), &f.known.words]));
    hits.take(100).map(|f| serde_json::json!({"path": f.path, "name": f.name, "about": f.known.about, "configurations": f.known.configs})).collect::<Vec<_>>().into()
}

/// How a part stands with its port, or its origin, at a spot.
/// `up` of it is out of that.
pub(super) fn turned(port: Option<([f64; 3], [f64; 3])>, s: &points::Spot, up: DVec3) -> (DVec3, DQuat) {
    let out = s.direction.unwrap_or(up);
    // Ports face each other; an origin stands on what it is dropped on.
    let (from, to, at) = match port {
        Some((at, d)) => (DVec3::from_array(d).normalize_or(DVec3::Z), -out, DVec3::from_array(at)),
        None => (up, out, DVec3::ZERO),
    };
    let q = DQuat::from_rotation_arc(from, to);
    (s.at - q * at, q)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, props: &[(&str, &str)], configs: &[&str]) -> mendy_document::Document {
        let mut d = mendy_document::Document::new(name);
        d.props = props.iter().map(|(n, v)| Prop { name: n.to_string(), value: v.to_string() }).collect();
        d.configs.list = configs.iter().map(|c| mendy_document::config::Config { name: c.to_string(), ..Default::default() }).collect();
        d
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mendy-shelf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Folders are groups, files in them items; names, numbers in them as
    /// numbers, and properties are searched.
    /// What comes with Mendy is whole: parts with a picture and a
    /// description, and nothing of the computer they were made on.
    #[test]
    fn the_parts_that_come_with_it() {
        let (tree, _) = read(&[Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/Drone Parts")]);
        let mut all = vec![];
        tree.iter().for_each(|f| f.all(&mut all));
        assert!(all.len() >= 11, "{}", all.len());
        for f in all {
            let text = std::fs::read_to_string(&f.path).unwrap();
            assert!(!text.contains("/home/") && !text.contains("/tmp/") && !text.contains(":\\\\"), "{}", f.name);
            assert!(mendy_document::Document::from_json(&text).is_ok() && !f.known.about.is_empty(), "{}", f.name);
            assert!(picture_in(&f.path).is_some(), "{} has no picture", f.name);
        }
    }

    #[test]
    fn a_folder_is_a_library() {
        let d = temp("folder");
        std::fs::create_dir_all(d.join("Bolts/Long")).unwrap();
        std::fs::create_dir_all(d.join("Empty")).unwrap();
        for (p, doc) in [
            ("Bolts/M10.mcpart", part("M10", &[("Description", "Hex bolt"), ("Vendor", "Acme")], &["Short", "Long"])),
            ("Bolts/M8.mcpart", part("M8", &[], &[])),
            ("Bolts/Long/M6.mendy", part("M6", &[], &[])),
        ] {
            std::fs::write(d.join(p), doc.to_json()).unwrap();
        }
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        std::fs::write(d.join("broken.mcpart"), "x").unwrap();
        let (tree, more) = read(&[d.clone(), d.join("gone")]);
        assert!(!more && tree[1].missing && !tree[0].missing);
        let bolts = &tree[0].folders[0];
        assert_eq!((tree[0].folders.len(), bolts.name.as_str()), (1, "Bolts"), "an empty folder is no group");
        assert_eq!(bolts.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["M8", "M10"]);
        assert_eq!(bolts.files[1].known.configs, ["Short", "Long"]);
        assert_eq!(bolts.files[1].known.about, "Hex bolt");
        let mut all = vec![];
        tree[0].all(&mut all);
        let hits = |s: &str| all.iter().filter(|f| matches(f, s)).map(|f| f.name.clone()).collect::<Vec<_>>();
        assert_eq!(all.len(), 4, "a broken file is still shown");
        assert_eq!(hits("acme HEX"), ["M10"]);
        assert_eq!(hits("m"), ["M8", "M10", "M6"]);
        assert!(hits("acme m8").is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// The picture on the second line of a file, made small.
    #[test]
    fn the_picture_in_a_file() {
        let d = temp("picture");
        let rgb: Vec<u8> = (0..256 * 256).flat_map(|_| [200u8, 100, 50]).collect();
        let png = crate::mcp::png::base64(&crate::mcp::png::encode(256, 256, &rgb));
        let f = d.join("a.mcpart");
        std::fs::write(&f, format!("{{\n  \"preview\": \"{png}\",\n  \"name\": \"a\"\n}}")).unwrap();
        let (data, size) = picture_in(&f).unwrap();
        assert_eq!((size, &data[..4]), ([64, 64], &[200u8, 100, 50, 255][..]));
        std::fs::write(&f, "{\n  \"name\": \"a\"\n}").unwrap();
        assert!(picture_in(&f).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Dropped on a face, its origin stands on it; with a port, that faces
    /// it. Undo takes it out again in one step.
    #[test]
    fn a_file_goes_into_the_assembly() {
        let d = temp("put");
        let f = d.join("Post.mcpart");
        let mut doc = part("Post", &[], &["Short", "Long"]);
        doc.add_feature(mendy_document::FeatureKind::Extra(mendy_document::extra::Extra::Imported { file: "x".into(), data: Default::default() }));
        std::fs::write(&f, doc.to_json()).unwrap();
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        crate::mcp::perform(&mut cad, &mut k, "new_document", &serde_json::json!({"kind": "assembly"}));
        assert!(cad.in_assembly());
        let spot = points::Spot { direction: Some(DVec3::X), ..points::Spot::free(DVec3::new(50.0, 1.0, 2.0)) };
        let name = put(&mut cad, &mut k, &f, Some("Long"), &spot).unwrap();
        let c = cad.asm.as_ref().unwrap().a.comps[0].clone();
        assert!(name.starts_with("Post"), "{name}");
        assert!((c.pose.q * DVec3::Y).distance(DVec3::X) < 1e-9 && c.pose.t.distance(spot.at) < 1e-9);
        let a = &cad.asm.as_ref().unwrap().a;
        assert_eq!(crate::assembly::configs_of(a, c.part).1, "Long");
        cad.undo();
        assert!(cad.asm.as_ref().unwrap().a.comps.is_empty());
        // On a face it rests on its lowest point, not on its origin.
        crate::mcp::perform(&mut cad, &mut k, "new_document", &serde_json::json!({"kind": "part", "discard_changes": true}));
        crate::mcp::perform(&mut cad, &mut k, "box", &serde_json::json!({"center": [0, 0, 0], "size": [10, 20, 10]}));
        std::fs::write(&f, cad.doc.to_json()).unwrap();
        crate::mcp::perform(&mut cad, &mut k, "new_document", &serde_json::json!({"kind": "assembly", "discard_changes": true}));
        let face = points::Spot { kind: "face", direction: Some(DVec3::Y), ..points::Spot::free(DVec3::new(0.0, 5.0, 0.0)) };
        put(&mut cad, &mut k, &f, None, &face).unwrap();
        let t = cad.asm.as_ref().unwrap().a.comps.last().unwrap().pose.t;
        assert!(t.distance(DVec3::new(0.0, 15.0, 0.0)) < 1e-4, "{t}");
        // A port goes against it, and the part comes from there.
        let (at, q) = turned(Some(([0.0, 0.0, 30.0], [0.0, 0.0, 1.0])), &spot, DVec3::Y);
        assert!((q * DVec3::Z).distance(-DVec3::X) < 1e-9 && at.distance(spot.at + DVec3::X * 30.0) < 1e-9);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
