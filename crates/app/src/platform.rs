//! Files and questions: the dialogs of the system on the desktop, and those
//! of the page in the browser. Opened files arrive in an inbox on both, since
//! a browser hands them over later.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;

use crate::state::Cad;

pub const WEB: bool = cfg!(target_arch = "wasm32");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Part,
    /// A part to put into the assembly.
    Component,
    Equations,
    Points,
    Format,
    /// What a forming tool presses.
    Press,
    /// Insert Part: the part whose bodies come in.
    InsertPart,
    /// Sketch Picture.
    Picture,
    /// A picture for the title block of a drawing.
    Logo,
    /// Insert DXF into the open sketch.
    SketchDxf,
    /// Compare Documents: the other version of the part.
    Compare,
    /// A part to draw, from the drawing's View Palette.
    DrawingModel,
    /// A font file to add (the browser has no fonts of the computer).
    Font,
}

/// What File > Open reads itself (plugins may open more).
pub const OPENS: &[&str] = &["mcpart", "mcasm", "mcdrw", "mendy", "mendyasm", "mendydrw", "step", "stp", "brep", "brp", "stl", "obj", "3mf", "dxf", "dwg", "sldprt", "sldasm", "slddrw", "ipt", "iam", "f3d", "f3z", "catpart", "catproduct", "par", "prt", "x_t", "x_b", "sat", "igs", "iges", "skp", "3dm", "fcstd"];

impl Pick {
    fn filter(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Pick::Part => ("All that can be opened", OPENS),
            Pick::Component => ("Mendy CAD Part or Assembly, or a DXF Plan", mendy_document::files::COMPONENTS),
            Pick::Press | Pick::InsertPart => ("Mendy CAD Part", mendy_document::files::PARTS),
            Pick::Equations => ("Equations", &["txt"]),
            Pick::Points => ("Points", &["txt", "csv", "sldcrv"]),
            Pick::Format => ("Sheet Format", mendy_document::files::FORMATS),
            Pick::Picture => ("Pictures", crate::looks_ui::PICTURE_EXTS),
            Pick::Logo => ("Pictures", crate::drawing::pictures::EXTS),
            Pick::SketchDxf => ("DXF", &["dxf", "DXF"]),
            Pick::Compare => ("Mendy CAD Part", mendy_document::files::PARTS),
            Pick::DrawingModel => ("Mendy CAD Part", mendy_document::files::PARTS),
            Pick::Font => ("Fonts", &["ttf", "otf", "TTF", "OTF"]),
        }
    }
}

pub struct Opened {
    pub pick: Pick,
    /// File name, without the folder.
    pub name: String,
    pub path: Option<PathBuf>,
    pub text: Result<String, String>,
    /// The contents as they are, in the browser, for files that are not
    /// text (a binary STL, a 3MF); `text` is empty then.
    pub bytes: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Save,
    Discard,
    Cancel,
}

/// What the page does for us (see `web/`).
pub struct Host {
    /// Let the user pick a file: accepted extensions, and what to call with
    /// its name and contents.
    pub pick: fn(String, Box<dyn FnOnce(String, Vec<u8>)>),
    pub download: fn(&str, &[u8]),
    pub confirm: fn(&str) -> bool,
    /// Show a PDF in a tab of its own.
    pub show_pdf: fn(&str, &[u8]),
    /// Seconds since 1970, local time.
    pub now: fn() -> f64,
    /// Keep work in the page's storage (a file name and its contents), or
    /// forget it (two empty strings).
    pub keep: fn(&str, &str),
    /// What was kept: file name, contents, and when, as the page says it.
    pub kept: fn() -> Option<(String, String, String)>,
    /// Files kept in the browser (see `stored`): keep one under a name,
    pub files_put: fn(&str, &str, Box<dyn FnOnce(Result<(), String>)>),
    /// list them (JSON: name, size, time, when),
    pub files_list: fn(Box<dyn FnOnce(String)>),
    /// read one,
    pub files_get: fn(&str, Box<dyn FnOnce(Result<String, String>)>),
    /// and forget one.
    pub files_remove: fn(&str, Box<dyn FnOnce()>),
    /// The screen is mostly touched with fingers (a tablet or phone with no
    /// mouse): the page's `pointer: coarse`.
    pub coarse: fn() -> bool,
    /// A stylus is on or just above the screen: touches now are the palm.
    pub pen_near: fn() -> bool,
    /// Full screen on or off.
    pub fullscreen: fn(),
    /// The screen keyboard may come up for text fields (false: the app's
    /// own keyboard types instead).
    pub soft_keyboard: fn(bool),
}

static HOST: OnceLock<Host> = OnceLock::new();
static INBOX: Mutex<Vec<Opened>> = Mutex::new(vec![]);
static UNSAVED: AtomicBool = AtomicBool::new(false);
/// Work brought back from the page's storage is still unsaved.
static RECOVERED: AtomicBool = AtomicBool::new(false);

pub fn set_host(host: Host) {
    let _ = HOST.set(host);
}

/// Fingers are the pointer of this screen (never on the desktop).
pub fn coarse() -> bool {
    HOST.get().is_some_and(|h| (h.coarse)())
}

/// A stylus is near the screen (the browser says so; never on the desktop).
pub fn pen_near() -> bool {
    HOST.get().is_some_and(|h| (h.pen_near)())
}

/// For the page: is there work that closing it would lose?
pub fn has_unsaved() -> bool {
    UNSAVED.load(Ordering::Relaxed)
}

/// Do something with what the page offers; nothing on the desktop.
pub fn with_host(f: impl FnOnce(&Host)) {
    if let Some(h) = HOST.get() {
        f(h);
    }
}

pub fn deliver(o: Opened) {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).push(o);
    wake();
}

/// What wakes the window from another thread (desktop): when nothing
/// happens, it draws rarely, so news from a thread asks for a frame.
#[cfg(not(target_arch = "wasm32"))]
static WAKER: Mutex<Option<winit::event_loop::EventLoopProxy<bevy::winit::WinitUserEvent>>> = Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
pub fn set_waker(w: Option<winit::event_loop::EventLoopProxy<bevy::winit::WinitUserEvent>>) {
    *WAKER.lock().unwrap_or_else(|e| e.into_inner()) = w;
}

/// A frame soon, from any thread.
pub fn wake() {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(w) = &*WAKER.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = w.send_event(bevy::winit::WinitUserEvent::WakeUp);
    }
}

/// Ask for a file to open; it comes to `receive`.
pub fn open(pick: Pick) {
    // For tests of the real window: the file that would be picked, or
    // several (a|b|c), one for each time a file is asked for.
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = std::env::var("MENDY_PICK").ok().map(|all| {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let list: Vec<&str> = all.split('|').collect();
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        PathBuf::from(list[n.min(list.len() - 1)])
    }) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = if mendy_document::import::foreign(&name) || matches!(pick, Pick::Picture | Pick::Logo | Pick::Font) { Ok(String::new()) } else { std::fs::read_to_string(&path).map_err(|e| e.to_string()) };
        deliver(Opened { pick, name, path: Some(path), text, bytes: None });
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (_filter, exts) = pick.filter();
        let mut dialog = rfd::FileDialog::new();
        if pick == Pick::Part {
            // And what plugins open.
            let plugin = crate::plugins::formats::open_extensions();
            let mut all: Vec<String> = exts.iter().map(|e| e.to_string()).collect();
            all.extend(plugin.iter().flat_map(|p| p.1.iter().cloned()));
            let upper: Vec<String> = all.iter().map(|e| e.to_uppercase()).collect();
            let both: Vec<&str> = all.iter().map(String::as_str).chain(upper.iter().map(String::as_str)).collect();
            dialog = dialog.add_filter(_filter, &both);
            for (n, e) in &plugin {
                let upper: Vec<String> = e.iter().map(|x| x.to_uppercase()).collect();
                let both: Vec<&str> = e.iter().map(String::as_str).chain(upper.iter().map(String::as_str)).collect();
                dialog = dialog.add_filter(n.as_str(), &both);
            }
            for (n, e) in [("Mendy CAD", mendy_document::files::ALL), ("STEP", &["step", "stp", "STEP", "STP"]), ("Mesh (STL, OBJ, 3MF)", &["stl", "obj", "3mf", "STL", "OBJ", "3MF"]), ("AutoCAD (DXF, DWG)", &["dxf", "dwg", "DXF", "DWG"]), ("SolidWorks", &["sldprt", "sldasm", "slddrw", "SLDPRT", "SLDASM", "SLDDRW"]), ("Autodesk Inventor and Fusion", &["ipt", "iam", "f3d", "f3z"])] {
                dialog = dialog.add_filter(n, e);
            }
        } else {
            dialog = dialog.add_filter(_filter, exts);
        }
        if let Some(path) = dialog.pick_file() {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // Others are read where they are needed.
            let text = if mendy_document::import::foreign(&name) || matches!(pick, Pick::Picture | Pick::Logo | Pick::Font) { Ok(String::new()) } else { std::fs::read_to_string(&path).map_err(|e| e.to_string()) };
            deliver(Opened { pick, name, path: Some(path), text, bytes: None });
        }
    }
    // The browser keeps documents itself; the computer's files are a click further.
    #[cfg(target_arch = "wasm32")]
    if crate::stored::from_browser(pick) {
        crate::stored::ask_open(pick);
    } else {
        pick_from_computer(pick);
    }
}

/// Opens a file of the computer as File > Open does.
pub fn open_path(path: PathBuf) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let text = if mendy_document::import::foreign(&name) { Ok(String::new()) } else { std::fs::read_to_string(&path).map_err(|e| e.to_string()) };
    deliver(Opened { pick: Pick::Part, name, path: Some(path), text, bytes: None });
}

/// In the browser: let the user pick a file of the computer.
pub fn pick_from_computer(pick: Pick) {
    #[cfg(not(target_arch = "wasm32"))]
    open(pick);
    #[cfg(target_arch = "wasm32")]
    if let Some(host) = HOST.get() {
        let (_filter, exts) = pick.filter();
        // Phones do not know ".mcpart" and would refuse to pick such files.
        let accept = if matches!(pick, Pick::Part | Pick::Component | Pick::Format) { String::new() } else { exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(",") };
        (host.pick)(accept, Box::new(move |name, bytes| {
            let o = if mendy_document::import::foreign(&name) || matches!(pick, Pick::Picture | Pick::Logo | Pick::Font) { Opened { pick, name, path: None, text: Ok(String::new()), bytes: Some(bytes) } } else { Opened { pick, name, path: None, text: String::from_utf8(bytes).map_err(|_| "this is not a text file".to_string()), bytes: None } };
            deliver(o)
        }));
    }
}

/// Where to save a file; never in the browser, which has downloads instead.
pub fn save_path(filter: &str, ext: &str, name: &str) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        // For tests: without the dialog.
        if let Ok(dir) = std::env::var("MENDY_SAVE_DIR") {
            return Some(PathBuf::from(dir).join(format!("{name}.{ext}")));
        }
        let mut p = rfd::FileDialog::new().add_filter(filter, &[ext]).set_file_name(format!("{name}.{ext}")).save_file()?;
        if p.extension().is_none() {
            p.set_extension(ext);
        }
        Some(p)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (filter, ext, name);
        None
    }
}

pub fn pick_folder() -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(p) = std::env::var("MENDY_PICK_FOLDER") {
        return Some(PathBuf::from(p));
    }
    #[cfg(not(target_arch = "wasm32"))]
    return rfd::FileDialog::new().pick_folder();
    #[cfg(target_arch = "wasm32")]
    None
}

pub fn download(name: &str, bytes: &[u8]) {
    if let Some(host) = HOST.get() {
        (host.download)(name, bytes);
    }
}

/// Write a file whole or not at all: into a new file beside it first,
/// flushed to the disk, then put in its place. A save that fails (a full
/// disk, a cut in power) leaves the file there was as it was.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_atomic(path: impl AsRef<std::path::Path>, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    let path = path.as_ref();
    // Through a link to the file it points at, which stays a link.
    let path = match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => std::fs::canonicalize(path)?,
        _ => path.to_path_buf(),
    };
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.saving", std::process::id()));
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes.as_ref())?;
        f.sync_all()?;
        // Who may read it stays as it was.
        if let Ok(m) = std::fs::metadata(&path) {
            let _ = std::fs::set_permissions(&tmp, m.permissions());
        }
        std::fs::rename(&tmp, &path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written?;
    // The rename itself on the disk too.
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// The browser has no files of its own (see download and stored).
#[cfg(target_arch = "wasm32")]
pub fn write_atomic(path: impl AsRef<std::path::Path>, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    std::fs::write(path, bytes)
}

/// Show a folder in the system's own window for files.
pub fn show_folder(path: &std::path::Path) {
    let program = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    if !WEB {
        let _ = std::process::Command::new(program).arg(path).spawn();
    }
}

/// Show a PDF, to be printed from there.
pub fn show_pdf(name: &str, bytes: &[u8]) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = std::env::temp_dir().join(name.replace(['/', '\\'], "_"));
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        #[cfg(target_os = "windows")]
        let run = std::process::Command::new("explorer").arg(&path).spawn();
        #[cfg(target_os = "macos")]
        let run = std::process::Command::new("open").arg(&path).spawn();
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let run = std::process::Command::new("xdg-open").arg(&path).spawn();
        run.map(|_| ()).map_err(|e| format!("no PDF viewer could be started: {e}"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(host) = HOST.get() {
            (host.show_pdf)(name, bytes);
        }
        Ok(())
    }
}

/// Seconds since 1970 (UTC), in the browser too.
pub fn unix_secs() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    return std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    #[cfg(target_arch = "wasm32")]
    return HOST.get().map_or(0.0, |h| (h.now)());
}

/// The date, as 2026-11-30.
pub fn today() -> String {
    // The local date, not that of Greenwich.
    #[cfg(unix)]
    if let Some(s) = std::process::Command::new("date").arg("+%Y-%m-%d").output().ok().and_then(|o| String::from_utf8(o.stdout).ok()).map(|s| s.trim().to_string()).filter(|s| s.len() == 10) {
        return s;
    }
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetLocalTime(time: *mut [u16; 8]);
        }
        let mut t = [0u16; 8];
        // SAFETY: SYSTEMTIME is eight 16-bit numbers: year, month, weekday, day...
        unsafe { GetLocalTime(&mut t) };
        return format!("{:04}-{:02}-{:02}", t[0], t[1], t[3]);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    #[cfg(target_arch = "wasm32")]
    let secs = HOST.get().map_or(0.0, |h| (h.now)());
    // Civil date from the number of days (Howard Hinnant's algorithm).
    let z = (secs / 86400.0).floor() as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Hand opened files to whoever asked for them.
pub fn receive(mut cad: ResMut<Cad>) {
    UNSAVED.store(cad.dirty_file || cad.asm.as_ref().is_some_and(|a| a.unsaved()) || cad.drawing.as_ref().is_some_and(|d| d.dirty) || cad.tabs.iter().any(|t| crate::tabs::unsaved(t)), Ordering::Relaxed);
    crate::stored::receive(&mut cad);
    let files = std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
    for f in files {
        match f.pick {
            Pick::Part => crate::commands::part_opened(&mut cad, f),
            Pick::Component => crate::assembly::inserted(&mut cad, f),
            Pick::Equations => crate::equations_ui::file_opened(&mut cad, f),
            Pick::Press => crate::extra_ui::press_opened(&mut cad, f),
            Pick::InsertPart => crate::extra_ui::insert_opened(&mut cad, f),
            Pick::Points => crate::extra_ui::points_opened(&mut cad, f),
            Pick::Format => crate::drawing::format_opened(&mut cad, f),
            Pick::Picture => crate::picture_ui::picture_opened(&mut cad, f),
            Pick::Logo => crate::drawing::pictures::opened(&mut cad, f),
            Pick::SketchDxf => crate::picture_ui::dxf_opened(&mut cad, f),
            Pick::Compare => crate::evaluate::compare_opened(&mut cad, f),
            Pick::DrawingModel => crate::drawing::models::file_opened(&mut cad, f),
            Pick::Font => crate::font_pick::font_opened(&mut cad, f),
        }
    }
    if RECOVERED.swap(false, Ordering::Relaxed) {
        match cad.drawing.as_mut() {
            Some(d) => d.dirty = true,
            None => cad.dirty_file = true,
        }
    }
}

/// In the browser: download the document as Save would keep it.
pub fn download_copy(cad: &mut Cad) {
    let (name, text) = snapshot(cad);
    download(&name, text.as_bytes());
    cad.set_status(format!("Downloaded {name}"));
}

/// The file that Save would give now, as name and contents.
fn snapshot(cad: &Cad) -> (String, String) {
    if let Some(dwg) = &cad.drawing {
        let assembly = cad.asm.as_ref().filter(|a| a.editing.is_none()).map(|a| &a.a);
        return (format!("{}.{}", dwg.d.name, mendy_document::drawing::EXT), dwg.d.pack(&cad.doc, assembly));
    }
    if let Some(asm) = &cad.asm {
        let text = crate::assembly::layout::so_far(cad).map_or_else(|| asm.a.to_json(), |a| a.to_json());
        return (format!("{}.{}", asm.a.name, mendy_document::assembly::EXT), text);
    }
    (format!("{}.{}", cad.doc.name, mendy_document::files::PART), cad.doc.to_json())
}

/// In the browser: keep unsaved work in the page's storage now and then, so
/// that a tab closed by mistake loses little. The next start offers it back.
pub fn keep_work(cad: Res<Cad>, time: Res<Time>, mut last: Local<(f64, u64, bool)>) {
    let Some(host) = HOST.get() else {
        // Real time: the app's own clock hardly moves while it is idle.
        #[cfg(not(target_arch = "wasm32"))]
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        #[cfg(target_arch = "wasm32")]
        let now = time.elapsed_secs_f64();
        desktop_keep(&cad, now, &mut last);
        return;
    };
    let now = time.elapsed_secs_f64();
    if !last.2 {
        // First the question whether to open what was kept.
        last.2 = true;
        crate::stored::refresh();
        last.0 = now;
        if let Some((name, text, when)) = (host.kept)() {
            if (host.confirm)(&format!("Mendy CAD kept work that was not saved: {name} ({when}).\n\nOpen it?")) {
                deliver(Opened { pick: Pick::Part, name, path: None, text: Ok(text), bytes: None });
                RECOVERED.store(true, Ordering::Relaxed);
            } else {
                (host.keep)("", "");
            }
        }
        return;
    }
    if now - last.0 < 5.0 {
        return;
    }
    last.0 = now;
    if !has_unsaved() {
        if last.1 != 0 {
            (host.keep)("", "");
            last.1 = 0;
        }
        return;
    }
    let (name, text) = snapshot(changed_doc(&cad).unwrap_or(&cad));
    let sum = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&name, &text).hash(&mut h);
        h.finish() | 1
    };
    if sum != last.1 {
        (host.keep)(&name, &text);
        last.1 = sum;
    }
}

// ---------------------------------------------------------------------
// Auto-recover on the desktop
// ---------------------------------------------------------------------

/// Work that was not saved, kept by the last run: name, contents, when.
static FOUND: Mutex<Option<(String, String, String)>> = Mutex::new(None);
/// Has this run kept something? Another one running beside it keeps its own.
static KEPT: AtomicBool = AtomicBool::new(false);

fn kept_file() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("autosave").join("kept.json"))
}

/// The local date and time, "2026-12-07 14:05".
fn now_text() -> String {
    #[cfg(unix)]
    if let Some(s) = std::process::Command::new("date").arg("+%Y-%m-%d %H:%M").output().ok().and_then(|o| String::from_utf8(o.stdout).ok()).map(|s| s.trim().to_string()).filter(|s| s.len() == 16) {
        return s;
    }
    today()
}

/// A document with changes to keep: the one in front, or else another that is
/// open. One that is saved is never offered back as unsaved.
pub fn changed_doc(cad: &Cad) -> Option<&Cad> {
    std::iter::once(cad).filter(|c| !c.home).chain(cad.tabs.iter().map(|t| &**t)).find(|c| crate::tabs::unsaved(c))
}

/// Does the program close as it should? Not when the engine ends it because
/// of a fault: nobody was asked about unsaved work then.
fn closes_well<'a>(exits: impl Iterator<Item = &'a bevy::app::AppExit>) -> bool {
    let all: Vec<_> = exits.collect();
    !all.is_empty() && all.iter().all(|e| e.is_success())
}

/// The program closes as it should, after the question about unsaved work:
/// what this run kept is not offered back at the next start.
pub fn forget_kept(mut exit: MessageReader<bevy::app::AppExit>) {
    if WEB || !closes_well(exit.read()) || !KEPT.swap(false, Ordering::Relaxed) {
        return;
    }
    if let Some(f) = kept_file() {
        let _ = std::fs::remove_file(f);
    }
}

/// Desktop: unsaved work is written to the data folder every minute, and
/// taken away once it is saved; a crash leaves it for the next start.
fn desktop_keep(cad: &Cad, now: f64, last: &mut (f64, u64, bool)) {
    if WEB {
        return;
    }
    let Some(file) = kept_file() else { return };
    if !last.2 {
        last.2 = true;
        last.0 = now;
        let found = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|v| Some((v["name"].as_str()?.to_string(), v["text"].as_str()?.to_string(), v["when"].as_str().unwrap_or_default().to_string())));
        *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = found;
        return;
    }
    // What the last run left is not overwritten before it is decided on.
    if FOUND.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        return;
    }
    // Saved: the copy goes at once, not a minute later, else a program closed
    // in between would offer work back that was saved.
    let Some(doc) = changed_doc(cad) else {
        if last.1 != 0 {
            let _ = std::fs::remove_file(&file);
            KEPT.store(false, Ordering::Relaxed);
            last.1 = 0;
        }
        return;
    };
    if now - last.0 < 60.0 {
        return;
    }
    last.0 = now;
    let (name, text) = snapshot(doc);
    let sum = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&name, &text).hash(&mut h);
        h.finish() | 1
    };
    if sum == last.1 {
        return;
    }
    if write_kept(&file, doc, &name, &text) {
        last.1 = sum;
    }
}

fn write_kept(file: &std::path::Path, doc: &Cad, name: &str, text: &str) -> bool {
    let body = serde_json::json!({ "name": name, "text": text, "when": now_text(), "path": doc.path });
    let tmp = file.with_extension("tmp");
    let ok = file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&tmp, body.to_string()).is_ok() && std::fs::rename(&tmp, file).is_ok();
    if ok {
        KEPT.store(true, Ordering::Relaxed);
    }
    ok
}

/// The program has to end now: unsaved work is written at once, to be offered
/// at the next start. Is there any, and is it safe?
pub fn keep_now(cad: &Cad) -> Option<bool> {
    let doc = changed_doc(cad)?;
    let (name, text) = snapshot(doc);
    Some(kept_file().is_some_and(|f| write_kept(&f, doc, &name, &text)))
}

/// The question at start whether to open what the last run kept.
pub fn recover_window(ctx: &bevy_egui::egui::Context, cad: &mut Cad) {
    use bevy_egui::egui;
    let found = FOUND.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some((name, text, when)) = found else { return };
    let (mut open, mut drop) = (false, false);
    egui::Window::new("Recover Unsaved Work").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
        ui.label(format!("Mendy CAD kept work that was not saved when it last closed:\n\n{name}  ({when})"));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            open = ui.button("Open It").clicked();
            drop = ui.button("Discard").clicked();
        });
    });
    if open || drop {
        *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(f) = kept_file() {
            let _ = std::fs::remove_file(f);
        }
    }
    if open {
        deliver(Opened { pick: Pick::Part, name, path: None, text: Ok(text), bytes: None });
        RECOVERED.store(true, Ordering::Relaxed);
        cad.set_status("Recovered. Save it to keep it.");
    }
}

#[cfg(test)]
mod kept_tests {
    use bevy::app::AppExit;

    #[test]
    fn only_a_proper_close_forgets_the_copy() {
        let well = |e: &[AppExit]| super::closes_well(e.iter());
        assert!(well(&[AppExit::Success]));
        assert!(!well(&[]) && !well(&[AppExit::error()]) && !well(&[AppExit::Success, AppExit::error()]));
    }
}
