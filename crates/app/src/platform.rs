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
    Equations,
    Points,
}

impl Pick {
    fn filter(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Pick::Part => ("Mendy CAD Part", &["mendy"]),
            Pick::Equations => ("Equations", &["txt"]),
            Pick::Points => ("Points", &["txt", "csv", "sldcrv"]),
        }
    }
}

pub struct Opened {
    pub pick: Pick,
    /// File name, without the folder.
    pub name: String,
    pub path: Option<PathBuf>,
    pub text: Result<String, String>,
}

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
}

static HOST: OnceLock<Host> = OnceLock::new();
static INBOX: Mutex<Vec<Opened>> = Mutex::new(vec![]);
static UNSAVED: AtomicBool = AtomicBool::new(false);

pub fn set_host(host: Host) {
    let _ = HOST.set(host);
}

/// For the page: is there work that closing it would lose?
pub fn has_unsaved() -> bool {
    UNSAVED.load(Ordering::Relaxed)
}

fn deliver(o: Opened) {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).push(o);
}

/// Ask for a file to open; it comes to `receive`.
pub fn open(pick: Pick) {
    let (_filter, exts) = pick.filter();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = rfd::FileDialog::new().add_filter(_filter, exts).pick_file() {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        deliver(Opened { pick, name, path: Some(path), text });
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(host) = HOST.get() {
        // Phones do not know ".mendy" and would refuse to pick such files.
        let accept = if pick == Pick::Part { String::new() } else { exts.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(",") };
        (host.pick)(accept, Box::new(move |name, bytes| deliver(Opened { pick, name, path: None, text: String::from_utf8(bytes).map_err(|_| "this is not a text file".to_string()) })));
    }
}

/// Where to save a file; never in the browser, which has downloads instead.
pub fn save_path(filter: &str, ext: &str, name: &str) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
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

pub fn download(name: &str, bytes: &[u8]) {
    if let Some(host) = HOST.get() {
        (host.download)(name, bytes);
    }
}

/// Unsaved work is about to be lost.
pub fn ask_save(name: &str) -> Answer {
    #[cfg(not(target_arch = "wasm32"))]
    {
        match rfd::MessageDialog::new().set_title("Mendy CAD").set_description(format!("Save changes to {name}?")).set_buttons(rfd::MessageButtons::YesNoCancel).show() {
            rfd::MessageDialogResult::Yes => Answer::Save,
            rfd::MessageDialogResult::No => Answer::Discard,
            _ => Answer::Cancel,
        }
    }
    #[cfg(target_arch = "wasm32")]
    match HOST.get() {
        Some(host) if !(host.confirm)(&format!("{name} has unsaved changes. Discard them?")) => Answer::Cancel,
        _ => Answer::Discard,
    }
}

/// Hand opened files to whoever asked for them.
pub fn receive(mut cad: ResMut<Cad>) {
    UNSAVED.store(cad.dirty_file, Ordering::Relaxed);
    let files = std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
    for f in files {
        match f.pick {
            Pick::Part => crate::commands::part_opened(&mut cad, f),
            Pick::Equations => crate::equations_ui::file_opened(&mut cad, f),
            Pick::Points => crate::extra_ui::points_opened(&mut cad, f),
        }
    }
}
