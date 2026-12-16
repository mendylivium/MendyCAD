//! OrcaSlicer, installed by the user and run as a program of its own: found,
//! checked, and given the plate to slice.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use mendy_document::print::{Stats, gcode};

/// Where OrcaSlicer is released.
pub const DOWNLOAD: &str = "https://github.com/OrcaSlicer/OrcaSlicer/releases/latest";

/// A slicer that answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Slicer {
    pub program: PathBuf,
    /// Words before ours: `run <id>` for a Flatpak.
    pub before: Vec<String>,
    /// "OrcaSlicer-2.5.3".
    pub version: String,
    /// Installed as: "AppImage", "Flatpak", "Program".
    pub how: &'static str,
}

impl Slicer {
    fn flatpak(&self) -> bool {
        self.how == "Flatpak"
    }

    fn command(&self, dir: &Path) -> std::process::Command {
        let mut c = std::process::Command::new(&self.program);
        if self.flatpak() {
            c.arg("run").arg(format!("--filesystem={}", dir.display()));
        }
        c.args(&self.before);
        quiet(&mut c);
        c
    }
}

#[cfg(windows)]
fn quiet(c: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    // No console window.
    c.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
fn quiet(_: &mut std::process::Command) {}

/// What is known of the slicer.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// Not looked for yet, or being looked for.
    Looking,
    Yes(Slicer),
    No,
}

static FOUND: Mutex<Option<Found>> = Mutex::new(None);

/// The slicer, once found; it starts looking the first time it is asked.
pub fn found() -> Found {
    let mut f = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    match &*f {
        Some(x) => x.clone(),
        None => {
            *f = Some(Found::Looking);
            drop(f);
            look_again();
            Found::Looking
        }
    }
}

/// Looks again (after the user installed it, or chose another).
pub fn look_again() {
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(Found::Looking);
    let _ = std::thread::Builder::new().name("find slicer".into()).spawn(|| {
        let r = find_now().map_or(Found::No, Found::Yes);
        *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
    });
}

/// The slicer, waiting for it to be found.
pub fn wait() -> Option<Slicer> {
    if FOUND.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        let r = find_now().map_or(Found::No, Found::Yes);
        *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
    }
    loop {
        match found() {
            Found::Yes(s) => return Some(s),
            Found::No => return None,
            Found::Looking => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

/// The path chosen by the user (Options ▸ 3D Printing), kept apart from the
/// preferences.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Chosen {
    pub slicer: Option<PathBuf>,
    /// Last presets used, for a new plate.
    pub printer: String,
    pub filament: String,
    pub process: String,
}

fn chosen_file() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("printing.json"))
}

pub fn chosen() -> Chosen {
    chosen_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn set_chosen(c: &Chosen) {
    if let Some(f) = chosen_file() {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(f, serde_json::to_string_pretty(c).unwrap_or_default());
    }
}

/// The folder the user's own presets are saved in.
pub fn own_presets() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("print-presets"))
}

/// Runs it with `--help`: OrcaSlicer's first line names it and its version.
pub fn check(program: &Path, before: &[String], how: &'static str) -> Option<Slicer> {
    let s = Slicer { program: program.to_path_buf(), before: before.to_vec(), version: String::new(), how };
    // On Windows `--help` writes to a console of its own (it attaches or
    // opens one), never to the pipe: OrcaSlicer is known by its DLL there,
    // and its version read from the program's file.
    if cfg!(windows) || program.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return windows_program(program).map(|version| Slicer { version, ..s });
    }
    let mut c = s.command(&std::env::temp_dir());
    // OrcaSlicer leaves a result.json where it runs: not in the user's folder.
    c.current_dir(std::env::temp_dir());
    c.arg("--help").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = c.spawn().ok()?;
    let mut out = child.stdout.take()?;
    // An AppImage takes a moment to open; a wrong program may never end.
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut text);
        let _ = tx.send(text);
    });
    let text = rx.recv_timeout(std::time::Duration::from_secs(30)).ok();
    let _ = child.kill();
    let _ = child.wait();
    let first = text?.lines().map(str::trim).find(|l| !l.is_empty())?.to_string();
    let lower = first.to_lowercase();
    if !lower.starts_with("orcaslicer") && !lower.starts_with("orca slicer") && !lower.starts_with("orca-slicer") {
        return None;
    }
    Some(Slicer { version: first.trim_end_matches(':').to_string(), ..s })
}

/// OrcaSlicer on Windows: its program, given or the one in a given folder,
/// with OrcaSlicer.dll beside it; its version from the program's file.
fn windows_program(program: &Path) -> Option<String> {
    let dir = program.parent()?;
    let has_dll = std::fs::read_dir(dir).ok()?.flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("OrcaSlicer.dll"));
    if !has_dll {
        return None;
    }
    let version = std::fs::read(program).ok().and_then(|b| file_version(&b));
    Some(version.map_or_else(|| "OrcaSlicer".to_string(), |v| format!("OrcaSlicer-{v}")))
}

/// The FILEVERSION of a Windows program (its VS_FIXEDFILEINFO), as "2.3.1".
pub fn file_version(bytes: &[u8]) -> Option<String> {
    const SIGNATURE: [u8; 4] = 0xFEEF_04BDu32.to_le_bytes();
    let at = bytes.windows(4).position(|w| w == SIGNATURE)?;
    let word = |i: usize| bytes.get(at + i..at + i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (ms, ls) = (word(8)?, word(12)?);
    let mut parts = vec![ms >> 16, ms & 0xffff, ls >> 16];
    if ls & 0xffff != 0 {
        parts.push(ls & 0xffff);
    }
    Some(parts.iter().map(u32::to_string).collect::<Vec<_>>().join("."))
}

/// What the user chose: the program, or a folder (or shortcut target's
/// folder) that holds it.
fn chosen_program(p: &Path) -> PathBuf {
    if p.is_dir() {
        for name in ["orca-slicer.exe", "OrcaSlicer.exe", "orca-slicer", "OrcaSlicer"] {
            if p.join(name).is_file() {
                return p.join(name);
            }
        }
    }
    p.to_path_buf()
}

fn on_path(names: &[&str]) -> Vec<PathBuf> {
    let Some(path) = std::env::var_os("PATH") else { return vec![] };
    std::env::split_paths(&path).flat_map(|d| names.iter().map(move |n| d.join(n))).filter(|p| p.is_file()).collect()
}

/// AppImages of OrcaSlicer in the usual folders, the newest first.
fn app_images() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return vec![] };
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = vec![];
    for d in ["Applications", "Downloads", "Apps", "AppImages", "bin", ".local/bin", "Desktop", "Programs"] {
        for e in std::fs::read_dir(home.join(d)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if name.contains("orca") && name.ends_with(".appimage") {
                let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                v.push((t, e.path()));
            }
        }
    }
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

const FLATPAKS: [&str; 3] = ["io.github.softfever.OrcaSlicer", "com.orcaslicer.OrcaSlicer", "io.github.orcaslicer.OrcaSlicer"];

/// Looks where OrcaSlicer is put by its installers, and asks each found.
pub fn find_now() -> Option<Slicer> {
    if crate::platform::WEB {
        return None;
    }
    if let Some(p) = chosen().slicer.map(|p| chosen_program(&p)) {
        let how = if p.to_string_lossy().to_lowercase().ends_with(".appimage") { "AppImage" } else { "Program" };
        if let Some(s) = check(&p, &[], how) {
            return Some(s);
        }
    }
    let mut programs: Vec<(PathBuf, &'static str)> = vec![];
    if cfg!(windows) {
        for var in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(d) = std::env::var_os(var).map(PathBuf::from) {
                for sub in ["OrcaSlicer", "Programs/OrcaSlicer", "Orca Slicer"] {
                    programs.push((d.join(sub).join("orca-slicer.exe"), "Program"));
                }
            }
        }
        programs.extend(on_path(&["orca-slicer.exe", "OrcaSlicer.exe"]).into_iter().map(|p| (p, "Program")));
    } else if cfg!(target_os = "macos") {
        programs.push((PathBuf::from("/Applications/OrcaSlicer.app/Contents/MacOS/OrcaSlicer"), "Program"));
        if let Some(h) = std::env::var_os("HOME") {
            programs.push((PathBuf::from(h).join("Applications/OrcaSlicer.app/Contents/MacOS/OrcaSlicer"), "Program"));
        }
    } else {
        programs.extend(on_path(&["orca-slicer", "OrcaSlicer", "orcaslicer"]).into_iter().map(|p| (p, "Program")));
        programs.extend(app_images().into_iter().map(|p| (p, "AppImage")));
    }
    for (p, how) in programs {
        if p.is_file() {
            if let Some(s) = check(&p, &[], how) {
                return Some(s);
            }
        }
    }
    if cfg!(target_os = "linux") {
        if let Some(flatpak) = on_path(&["flatpak"]).into_iter().next() {
            for id in FLATPAKS {
                let has = std::process::Command::new(&flatpak).args(["info", id]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
                if has {
                    if let Some(s) = check(&flatpak, &[id.to_string()], "Flatpak") {
                        return Some(s);
                    }
                }
            }
        }
    }
    None
}

/// What the slicer is given.
#[derive(Clone, Debug)]
pub struct Input {
    /// One binary STL for each object, in the bed's axes.
    pub stls: Vec<(String, Vec<u8>)>,
    pub machine: String,
    pub process: String,
    /// The JSON of each filament, the first one's first.
    pub filaments: Vec<String>,
    /// The filament of each object (0: the first), as `stls`.
    pub filament_ids: Vec<usize>,
    /// The color of each filament, for the preview.
    pub colours: Vec<[f32; 3]>,
    /// Slice; else only write the 3MF project.
    pub slice: bool,
    /// Also OrcaSlicer's sliced project (`.gcode.3mf`), as Bambu Lab
    /// printers take it.
    pub gcode_3mf: bool,
    /// Where the 3MF project goes, if wanted.
    pub project: Option<PathBuf>,
    /// The printable area's corner, to take off the G-code again.
    pub origin: [f64; 2],
    /// Of the plate and settings, to know later if it is out of date.
    pub key: u64,
    /// Which bed it is.
    pub bed: usize,
}

/// What came of it.
#[derive(Clone, Debug)]
pub struct Sliced {
    pub key: u64,
    /// The bed sliced.
    pub bed: usize,
    pub gcode: Option<PathBuf>,
    /// The sliced project (`.gcode.3mf`), when it was asked for.
    pub gcode_3mf: Option<PathBuf>,
    pub path: gcode::Toolpath,
    pub stats: Option<Stats>,
    pub project: Option<PathBuf>,
    /// The kinds of line in it, and the range of each value colored by.
    pub features: Vec<gcode::Feature>,
    pub ranges: Vec<(f32, f32)>,
    /// The color of each filament it was sliced with.
    pub colours: Vec<[f32; 3]>,
    /// The filaments of each layer, as bits (1 << filament).
    pub tools: Vec<u32>,
}

/// Slicing on a thread.
pub struct Job {
    pub stop: Arc<AtomicBool>,
    pub told: Arc<Mutex<String>>,
    pub since: std::time::Instant,
    pub rx: Mutex<Receiver<Result<Sliced, String>>>,
    pub what: &'static str,
}

impl Job {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// What came of it, once done.
    pub fn done(&self) -> Option<Result<Sliced, String>> {
        match self.rx.lock().ok()?.try_recv() {
            Ok(r) => Some(r),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("The slicer stopped.".into())),
        }
    }

    pub fn told(&self) -> String {
        self.told.lock().map(|t| t.clone()).unwrap_or_default()
    }
}

/// A slice nobody waits for any more (the document closed, Mendy quits)
/// stops, and OrcaSlicer with it.
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub const CANCELLED: &str = "Cancelled.";

pub fn start(s: Slicer, input: Input) -> Job {
    let (tx, rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let told = Arc::new(Mutex::new("Starting the slicer".to_string()));
    let what = if input.slice { "Slicing" } else { "Writing the project" };
    let (st, tt) = (stop.clone(), told.clone());
    let _ = std::thread::Builder::new().name("slice".into()).spawn(move || {
        let _ = tx.send(run(&s, input, &st, &tt));
    });
    Job { stop, told, since: std::time::Instant::now(), rx: Mutex::new(rx), what }
}

/// A fresh folder for one run.
fn work_dir(s: &Slicer) -> Result<PathBuf, String> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    // A Flatpak sees only folders given to it, and not the system's temp.
    let base = match std::env::var_os("HOME").filter(|_| s.flatpak()) {
        Some(h) => PathBuf::from(h).join(".cache/mendy-cad/print"),
        None => std::env::temp_dir().join("mendy-cad-print"),
    };
    let dir = base.join(format!("{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("out")).map_err(|e| format!("Cannot make a folder to slice in: {e}"))?;
    Ok(dir)
}

/// Runs the slicer and reads what it made. Blocking.
pub fn run(s: &Slicer, input: Input, stop: &AtomicBool, told: &Mutex<String>) -> Result<Sliced, String> {
    let tell = |t: &str| {
        if let Ok(mut x) = told.lock() {
            *x = t.to_string();
        }
    };
    let dir = work_dir(s)?;
    let write = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).map_err(|e| format!("Cannot write {name}: {e}"));
    write("machine.json", input.machine.as_bytes())?;
    write("process.json", input.process.as_bytes())?;
    let mut filaments = vec![];
    for (i, f) in input.filaments.iter().enumerate() {
        let name = format!("filament_{}.json", i + 1);
        write(&name, f.as_bytes())?;
        filaments.push(dir.join(name).display().to_string());
    }
    let mut files = vec![];
    for (i, (name, stl)) in input.stls.iter().enumerate() {
        let safe: String = name.chars().map(|c| if c.is_alphanumeric() || "-_".contains(c) { c } else { '_' }).collect();
        // A painted part comes as a 3MF (a zip), the rest as STL.
        let f = format!("{:02}_{safe}.{}", i + 1, if stl.starts_with(b"PK") { "3mf" } else { "stl" });
        write(&f, stl)?;
        files.push(dir.join(f));
    }
    if files.is_empty() {
        return Err("There is nothing on the plate.".into());
    }
    let out = dir.join("out");
    let mut c = s.command(&dir);
    c.current_dir(&dir);
    if input.slice {
        c.args(["--slice", "0", "--export-statistics"]);
    }
    c.args(["--arrange", "0"]);
    c.arg("--load-settings").arg(format!("{};{}", dir.join("machine.json").display(), dir.join("process.json").display()));
    c.arg("--load-filaments").arg(filaments.join(";"));
    // A 3MF says the filament of each of its triangles itself.
    if filaments.len() > 1 && !input.stls.iter().any(|s| s.1.starts_with(b"PK")) {
        let ids: Vec<String> = input.filament_ids.iter().map(|i| (i + 1).min(filaments.len()).to_string()).collect();
        c.arg("--load-filament-ids").arg(ids.join(","));
    }
    c.arg("--outputdir").arg(&out);
    if input.project.is_some() || input.slice && input.gcode_3mf {
        c.args(["--export-3mf", "project.3mf"]);
    }
    c.args(&files);
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    tell("Starting the slicer");
    let mut child = c.spawn().map_err(|e| format!("Cannot run {}: {e}", s.program.display()))?;
    // Its notes, the last ones kept for an error.
    let last = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut readers = vec![];
    for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
        let last = last.clone();
        readers.push(std::thread::spawn(move || {
            use std::io::BufRead;
            for line in std::io::BufReader::new(pipe).lines().map_while(Result::ok) {
                let l = line.trim();
                if l.is_empty() {
                    continue;
                }
                if let Ok(mut v) = last.lock() {
                    v.push(l.to_string());
                    if v.len() > 40 {
                        v.remove(0);
                    }
                }
            }
        }));
    }
    let status = loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_dir_all(&dir);
            return Err(CANCELLED.into());
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        let note = last.lock().ok().and_then(|v| v.iter().rev().find(|l| l.len() < 120 && !l.starts_with('[') && !l.contains(" - ")).cloned());
        tell(&note.map(|n| step_of(&n)).unwrap_or_else(|| "Slicing".into()));
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    for r in readers {
        let _ = r.join();
    }
    let result: serde_json::Value = std::fs::read_to_string(out.join("result.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let code = result["return_code"].as_i64().unwrap_or(if status.success() { 0 } else { -1 });
    if code != 0 || !status.success() {
        let said = result["error_string"].as_str().map(str::to_string).filter(|s| !s.is_empty() && s != "Success.");
        let tail = last.lock().map(|v| v.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join("\n")).unwrap_or_default();
        return Err(said.unwrap_or_else(|| format!("The slicer stopped ({}).\n{tail}", code)));
    }
    let project = match &input.project {
        Some(to) => {
            std::fs::copy(out.join("project.3mf"), to).map_err(|e| format!("Cannot save {}: {e}", to.display()))?;
            Some(to.clone())
        }
        None => None,
    };
    if !input.slice {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(Sliced { key: input.key, bed: input.bed, gcode: None, gcode_3mf: None, path: Default::default(), stats: None, project, features: vec![], ranges: vec![], colours: input.colours.clone(), tools: vec![] });
    }
    tell("Reading the G-code");
    let g = out.join("plate_1.gcode");
    let text = std::fs::read_to_string(&g).map_err(|e| format!("The slicer made no G-code ({e})."))?;
    let mut path = gcode::read(&text);
    if input.origin != [0.0; 2] {
        let (ox, oy) = (input.origin[0] as f32, input.origin[1] as f32);
        for m in &mut path.moves {
            for p in [&mut m.from, &mut m.to] {
                p[0] -= ox;
                p[1] -= oy;
            }
        }
    }
    let stats = std::fs::read_to_string(out.join("plate_1.statistics.json")).ok().and_then(|t| Stats::read(&t));
    let features = path.features();
    let ranges = super::ColorBy::ALL.iter().map(|c| path.range(|m| c.of(m))).collect();
    let gcode_3mf = Some(out.join("project.3mf")).filter(|p| input.gcode_3mf && p.is_file());
    let tools = path.layer_tools();
    Ok(Sliced { key: input.key, bed: input.bed, gcode: Some(g), gcode_3mf, path, stats, project, features, ranges, colours: input.colours.clone(), tools })
}

/// A short word on what the slicer is doing, from its notes.
fn step_of(note: &str) -> String {
    let n = note.to_lowercase();
    for (k, say) in [("load", "Loading"), ("slic", "Slicing"), ("perimeter", "Making walls"), ("infill", "Making infill"), ("support", "Making supports"), ("gcode", "Writing G-code"), ("export", "Writing G-code")] {
        if n.contains(k) {
            return say.into();
        }
    }
    "Slicing".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program file with a VS_FIXEDFILEINFO of version 2.3.1.0.
    fn exe_of_version() -> Vec<u8> {
        let mut b = b"MZ....some code....".to_vec();
        b.extend(0xFEEF_04BDu32.to_le_bytes());
        b.extend(0x0001_0000u32.to_le_bytes());
        b.extend(((2u32 << 16) | 3).to_le_bytes());
        b.extend((1u32 << 16).to_le_bytes());
        b.extend([0u8; 40]);
        b
    }

    #[test]
    fn the_version_of_a_windows_program_is_read_from_its_file() {
        assert_eq!(file_version(&exe_of_version()).as_deref(), Some("2.3.1"));
        assert_eq!(file_version(b"MZ no version here"), None);
    }

    #[test]
    fn orca_on_windows_is_known_by_its_dll_not_by_its_help() {
        let dir = std::env::temp_dir().join(format!("mendy-orca-win-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("orca-slicer.exe");
        std::fs::write(&exe, exe_of_version()).unwrap();
        // Without its DLL it is some other program.
        assert!(check(&exe, &[], "Program").is_none());
        std::fs::write(dir.join("OrcaSlicer.dll"), b"MZ").unwrap();
        let s = check(&exe, &[], "Program").unwrap();
        assert_eq!(s.version, "OrcaSlicer-2.3.1");
        // The folder chosen instead of the program.
        assert_eq!(chosen_program(&dir), exe);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_program_that_is_not_orca_is_not_taken() {
        let sh = PathBuf::from(if cfg!(windows) { "cmd.exe" } else { "/bin/echo" });
        assert!(check(&sh, &[], "Program").is_none());
    }
}
