//! Updating from inside the program. When the version beside the window
//! buttons turns blue, About (a click on it) has a button to update; the
//! newest release's file for this kind of install is downloaded, checked against
//! the SHA-256 GitHub keeps of it, and installed once Mendy CAD has closed.
//! Then it opens again.
//!
//! - Windows, installed by the setup: the new setup runs silently.
//! - Windows, from the .zip: the new .zip is unpacked over the folder.
//! - Linux, installed by install.sh: the new package's install.sh runs.
//! - Linux, run from the unpacked folder: the new files replace it.
//!
//! A program built from the source, or one in a folder it cannot write to,
//! only gets the download page.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bevy::prelude::*;
use bevy_egui::egui;

use crate::state::Cad;

/// One file of a release.
#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lower-case hex, from GitHub's "sha256:..." digest.
    pub sha256: Option<String>,
}

/// The newest release, as GitHub describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub assets: Vec<Asset>,
}

/// The release out of GitHub's answer to /releases/latest.
pub fn parse(v: &serde_json::Value) -> Option<Release> {
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    let assets = v["assets"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|a| {
                    Some(Asset {
                        name: a["name"].as_str()?.to_string(),
                        url: a["browser_download_url"].as_str()?.to_string(),
                        size: a["size"].as_u64().unwrap_or(0),
                        sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|d| d.to_ascii_lowercase()),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Release { version, assets })
}

/// How this copy was installed, so how it is updated.
#[derive(Clone, Debug, PartialEq)]
pub enum How {
    /// Windows, by the setup: the new setup, run silently.
    Setup,
    /// Windows, unpacked from the .zip into this folder.
    Zip(PathBuf),
    /// Linux, by install.sh into ~/.local/bin.
    Installed,
    /// Linux, run from the unpacked .tar.gz in this folder.
    Folder(PathBuf),
}

/// The file of the release that updates this kind of install.
pub fn pick<'a>(how: &How, assets: &'a [Asset]) -> Option<&'a Asset> {
    let fits = |a: &&Asset| {
        let n = a.name.to_ascii_lowercase();
        match how {
            How::Setup => n.contains("windows") && n.ends_with("-setup.exe"),
            How::Zip(_) => n.contains("windows") && n.ends_with(".zip"),
            How::Installed | How::Folder(_) => n.contains("linux") && n.ends_with(".tar.gz"),
        }
    };
    assets.iter().find(fits)
}

/// How this copy can be updated, if it can.
pub fn how_installed(exe: &Path, home: Option<&Path>) -> Option<How> {
    let dir = exe.parent()?;
    // Built from the source: cargo's target folder.
    if exe.components().any(|c| c.as_os_str() == "target") && dir.file_name().is_some_and(|n| n == "debug" || n == "release") {
        return None;
    }
    if cfg!(windows) {
        if dir.join("uninstall.exe").is_file() {
            return Some(How::Setup);
        }
        return writable(dir).then(|| How::Zip(dir.to_path_buf()));
    }
    if cfg!(target_os = "linux") {
        if home.is_some_and(|h| exe == h.join(".local/bin/mendy-cad")) {
            return Some(How::Installed);
        }
        if dir.join("install.sh").is_file() && writable(dir) {
            return Some(How::Folder(dir.to_path_buf()));
        }
    }
    None
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(".mendy-cad-write-test");
    let ok = std::fs::File::create(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn this_install() -> Option<How> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let home = std::env::var_os("HOME").map(PathBuf::from).map(|h| h.canonicalize().unwrap_or(h));
    how_installed(&exe, home.as_deref())
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Downloading { got: u64, total: u64 },
    /// Downloaded and checked: waiting for the unsaved work to be asked about.
    Ready { file: PathBuf, how: How },
    Failed(String),
}

static RELEASE: Mutex<Option<Release>> = Mutex::new(None);
static STEP: Mutex<Option<Step>> = Mutex::new(None);
/// The number of the download under way; one with another was cancelled.
static JOB: AtomicU64 = AtomicU64::new(0);
/// Set once the update is to be installed as the program closes.
static INSTALL: Mutex<Option<(PathBuf, How)>> = Mutex::new(None);

fn step() -> Option<Step> {
    STEP.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set(s: Option<Step>) {
    *STEP.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

/// What a download got to, unless it was cancelled.
fn tell(job: u64, s: Step) {
    let mut step = STEP.lock().unwrap_or_else(|e| e.into_inner());
    if JOB.load(Ordering::Relaxed) == job {
        *step = Some(s);
    }
}

/// Another download, or none.
fn next_job(s: Option<Step>) -> u64 {
    let mut step = STEP.lock().unwrap_or_else(|e| e.into_inner());
    *step = s;
    JOB.fetch_add(1, Ordering::Relaxed) + 1
}

/// This version; for trying the update, MENDY_AS_VERSION pretends another.
pub fn ours() -> &'static str {
    static OURS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    OURS.get_or_init(|| std::env::var("MENDY_AS_VERSION").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string()))
}

/// What the check for a newer version found.
pub fn remember(r: Release) {
    *RELEASE.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
}

/// It downloads, or is about to close and install.
pub fn busy() -> bool {
    matches!(step(), Some(Step::Downloading { .. } | Step::Ready { .. }))
}

/// Once downloaded: unsaved work is asked about, as when quitting; the
/// install starts when the program has closed.
pub fn tick(cad: &mut Cad) {
    let Some(Step::Ready { file, how }) = step() else { return };
    let mut install = INSTALL.lock().unwrap_or_else(|e| e.into_inner());
    if install.is_none() {
        *install = Some((file, how));
        if crate::commands::confirm_discard(cad, crate::prompt::Next::Quit) {
            cad.quit = true;
        }
    } else if cad.prompt.is_none() && !cad.quit {
        // The question about unsaved work was cancelled.
        *install = None;
        set(Some(Step::Failed("The update was not installed, because closing was cancelled.".into())));
        cad.about = true;
    }
}

/// How far a download is, on a slim bar.
fn bar(ui: &mut egui::Ui, got: u64, total: u64) {
    let f = if total > 0 { (got as f64 / total as f64).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 8.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 4.0, egui::Color32::from_rgb(222, 226, 232));
    // (No narrower than its round ends.)
    let done = egui::Rect::from_min_size(r.min, egui::vec2((r.width() * f).max(8.0), r.height()));
    ui.painter().rect_filled(done, 4.0, egui::Color32::from_rgb(0, 102, 204));
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("{:.1} of {:.1} MB", got as f64 / 1e6, total as f64 / 1e6)).size(11.5).weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(egui::RichText::new(format!("{:.0} %", f * 100.0)).size(11.5).weak()));
    });
}

/// In About: whether a newer version is out, Update, and how far it got.
pub fn section(ui: &mut egui::Ui) {
    use crate::prompt::button;
    use crate::topbar::{self, DOWNLOAD, Latest};
    let page = |ui: &egui::Ui| ui.ctx().open_url(egui::OpenUrl::new_tab(DOWNLOAD));
    let release = RELEASE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let strong = |t: String| egui::RichText::new(t).size(13.5).strong();
    match step() {
        Some(Step::Downloading { got, total }) => {
            ui.label(strong(format!("Downloading Mendy CAD {}…", release.map_or(String::new(), |r| r.version))));
            bar(ui, got, total);
            if button(ui, "Cancel", false) {
                next_job(None);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        Some(Step::Ready { .. }) => {
            ui.label(strong("Downloaded and checked. Closing to install it…".into()));
            return;
        }
        Some(Step::Failed(why)) => {
            ui.add(egui::Label::new(why).wrap());
            ui.horizontal(|ui| {
                if button(ui, "Try Again", true) {
                    set(None);
                }
                if button(ui, "Download Page", false) {
                    page(ui);
                }
            });
            return;
        }
        None => {}
    }
    match (topbar::update(), topbar::latest()) {
        (Some(v), _) => {
            ui.label(strong(format!("Mendy CAD {v} is out")));
            let how = this_install();
            let asset = how.as_ref().zip(release.as_ref()).and_then(|(h, r)| pick(h, &r.assets)).cloned();
            match how.zip(asset) {
                Some((how, a)) => {
                    ui.add(egui::Label::new(format!("It downloads {:.0} MB, then Mendy CAD closes, installs it and opens again. You are asked about unsaved work first.", a.size as f64 / 1e6)).wrap());
                    ui.add_space(4.0);
                    if button(ui, &format!("Update to {v}"), true) {
                        start(a, how);
                    }
                }
                None => {
                    ui.add(egui::Label::new("This copy cannot update itself: get the new one from the download page.").wrap());
                    ui.add_space(4.0);
                    if button(ui, "Download Page", true) {
                        page(ui);
                    }
                }
            }
        }
        (_, Latest::Is(_)) => {
            ui.label("This is the newest version.");
        }
        (_, Latest::Asking) => {
            ui.label("Looking for a newer version…");
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        (_, Latest::Unknown) => {
            ui.label("Whether a newer version is out is not known. Are you online?");
            if button(ui, "Look Again", false) {
                topbar::check(true);
            }
        }
    }
}

/// Where downloads wait to be installed.
fn folder() -> PathBuf {
    std::env::temp_dir().join("mendy-cad-update")
}

/// Download in the background, checking the SHA-256 as it comes.
fn start(a: Asset, how: How) {
    let job = next_job(Some(Step::Downloading { got: 0, total: a.size }));
    std::thread::spawn(move || {
        tell(job, match download(&a, job) {
            Ok(file) => Step::Ready { file, how },
            Err(e) => Step::Failed(e),
        });
    });
}

fn download(a: &Asset, job: u64) -> Result<PathBuf, String> {
    let Some(want) = a.sha256.clone() else {
        return Err("GitHub gave no checksum for the update, so it is not installed. Get it from the download page.".into());
    };
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
    let file = dir.join(&a.name);
    let part = dir.join(format!("{}.{job}.part", a.name));
    let agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(15))).timeout_per_read(Some(Duration::from_secs(60))).user_agent("mendy-cad").build().new_agent();
    let mut res = agent.get(&a.url).call().map_err(|e| format!("The download did not start ({e}). Are you online?"))?;
    let total = res.body().content_length().unwrap_or(a.size).max(1);
    let mut body = res.body_mut().as_reader();
    let mut out = std::fs::File::create(&part).map_err(|e| format!("Cannot write {}: {e}", part.display()))?;
    let mut hash = <sha2::Sha256 as sha2::Digest>::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut got = 0u64;
    loop {
        if JOB.load(Ordering::Relaxed) != job {
            drop(out);
            let _ = std::fs::remove_file(&part);
            return Err("Cancelled.".into());
        }
        let n = body.read(&mut buf).map_err(|e| format!("The download broke off ({e}). Try again."))?;
        if n == 0 {
            break;
        }
        got += n as u64;
        // Never more than GitHub said the file is, and a little.
        if a.size > 0 && got > a.size + 1024 {
            return Err("The download is bigger than the release says. It is not installed.".into());
        }
        sha2::Digest::update(&mut hash, &buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| format!("Cannot write {}: {e}", part.display()))?;
        tell(job, Step::Downloading { got, total });
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    let have: String = sha2::Digest::finalize(hash).iter().map(|b| format!("{b:02x}")).collect();
    if have != want {
        let _ = std::fs::remove_file(&part);
        return Err("The download does not match its checksum, so it is not installed. Try again, or use the download page.".into());
    }
    std::fs::rename(&part, &file).map_err(|e| format!("Cannot move {}: {e}", file.display()))?;
    Ok(file)
}

/// As the program closes: start what installs the update and opens the
/// program again, once this one has gone.
pub fn on_exit(mut exit: MessageReader<AppExit>) {
    if exit.read().next().is_none() {
        return;
    }
    let Some((file, how)) = INSTALL.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let Ok(exe) = std::env::current_exe() else { return };
    if let Err(e) = launch(&file, &how, &exe, std::process::id()) {
        warn!("update not started: {e}");
    }
}

/// Single quotes for PowerShell.
#[cfg(windows)]
fn ps(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

#[cfg(windows)]
fn launch(file: &Path, how: &How, exe: &Path, pid: u32) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let install = match how {
        How::Setup => format!("Start-Process -FilePath {} -ArgumentList '/S' -Wait", ps(file)),
        How::Zip(dir) => format!("Expand-Archive -LiteralPath {} -DestinationPath {} -Force", ps(file), ps(dir)),
        _ => return Ok(()),
    };
    let script = format!(
        "Wait-Process -Id {pid} -Timeout 60 -ErrorAction SilentlyContinue\r\nStart-Sleep -Milliseconds 500\r\ntry {{ {install} }} catch {{}}\r\nRemove-Item -LiteralPath {} -ErrorAction SilentlyContinue\r\nStart-Process -FilePath {}\r\n",
        ps(file),
        ps(exe)
    );
    let ps1 = folder().join("install.ps1");
    std::fs::write(&ps1, script)?;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
        .arg(&ps1)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(unix)]
fn launch(file: &Path, how: &How, exe: &Path, pid: u32) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let (mode, dir) = match how {
        How::Installed => ("installed", PathBuf::new()),
        How::Folder(d) => ("folder", d.clone()),
        _ => return Ok(()),
    };
    // The arguments come in as $1.., never as part of the script.
    const SCRIPT: &str = r#"
pid=$1 pkg=$2 mode=$3 dir=$4 exe=$5
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
x=$(mktemp -d) || exit 1
if tar -xzf "$pkg" -C "$x" && [ -f "$x/mendy-cad/mendy-cad" ]; then
    if [ "$mode" = installed ]; then sh "$x/mendy-cad/install.sh"; else cp -Rf "$x/mendy-cad/." "$dir/"; fi
fi
rm -rf "$x" "$pkg"
exec "$exe"
"#;
    std::process::Command::new("sh")
        .arg("-c")
        .arg(SCRIPT)
        .arg("mendy-cad-update")
        .arg(pid.to_string())
        .arg(file)
        .arg(mode)
        .arg(dir)
        .arg(exe)
        .process_group(0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(not(any(windows, unix)))]
fn launch(_: &Path, _: &How, _: &Path, _: u32) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        let v = serde_json::json!({
            "tag_name": "v0.11.1",
            "assets": [
                {"name": "mendy-cad-linux-x64.tar.gz", "browser_download_url": "https://x/l", "size": 7, "digest": "sha256:ABCD"},
                {"name": "mendy-cad-windows-x64-setup.exe", "browser_download_url": "https://x/s", "size": 5, "digest": "sha256:ef01"},
                {"name": "mendy-cad-windows-x64.zip", "browser_download_url": "https://x/z", "size": 6}
            ]
        });
        parse(&v).unwrap()
    }

    #[test]
    fn release_files_for_each_install() {
        let r = release();
        assert_eq!(r.version, "0.11.1");
        assert_eq!(r.assets[0].sha256.as_deref(), Some("abcd"));
        assert_eq!(r.assets[2].sha256, None);
        assert_eq!(pick(&How::Setup, &r.assets).unwrap().url, "https://x/s");
        assert_eq!(pick(&How::Zip(PathBuf::new()), &r.assets).unwrap().url, "https://x/z");
        assert_eq!(pick(&How::Installed, &r.assets).unwrap().url, "https://x/l");
        assert_eq!(pick(&How::Folder(PathBuf::new()), &r.assets).unwrap().url, "https://x/l");
    }

    /// Online, about 70 MB: the real Linux package of v0.9.10, checked and
    /// unpacked over a folder as the program would after closing.
    #[test]
    #[ignore]
    #[cfg(target_os = "linux")]
    fn real_download_and_folder_install() {
        let v: serde_json::Value = ureq::get("https://api.github.com/repos/mendylivium/MendyCAD/releases/tags/v0.9.10").header("User-Agent", "mendy-cad").call().unwrap().body_mut().read_to_string().map(|t| serde_json::from_str(&t).unwrap()).unwrap();
        let r = parse(&v).unwrap();
        let a = pick(&How::Installed, &r.assets).unwrap().clone();
        // A wrong checksum is refused.
        let mut bad = a.clone();
        bad.sha256 = Some("00".repeat(32));
        assert!(download(&bad, JOB.load(Ordering::Relaxed)).unwrap_err().contains("checksum"));
        let file = download(&a, JOB.load(Ordering::Relaxed)).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().len(), a.size);
        // Over a folder, once the (already ended) program is gone.
        let dir = std::env::temp_dir().join("mendy-cad-update-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mendy-cad"), "old").unwrap();
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        let pid = gone.id();
        gone.wait().unwrap();
        launch(&file, &How::Folder(dir.clone()), Path::new("/bin/true"), pid).unwrap();
        for _ in 0..300 {
            if !file.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!file.exists(), "the package is removed once installed");
        assert!(std::fs::metadata(dir.join("mendy-cad")).unwrap().len() > 1_000_000);
        assert!(dir.join("plugins/gear-generator/plugin.json").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What a cancelled download says no longer counts, also once another
    /// has begun.
    #[test]
    fn a_cancelled_download_is_silent() {
        let old = next_job(Some(Step::Downloading { got: 0, total: 9 }));
        tell(old, Step::Downloading { got: 4, total: 9 });
        assert_eq!(step(), Some(Step::Downloading { got: 4, total: 9 }));
        next_job(None);
        tell(old, Step::Downloading { got: 5, total: 9 });
        assert!(step().is_none() && !busy());
        let new = next_job(Some(Step::Downloading { got: 0, total: 9 }));
        tell(old, Step::Failed("Cancelled.".into()));
        assert!(new != old && busy());
        next_job(None);
    }

    #[test]
    fn built_from_source_is_not_updated() {
        assert_eq!(how_installed(Path::new("/home/u/src/Mendy Cad/target/debug/mendy-cad"), Some(Path::new("/home/u"))), None);
        assert_eq!(how_installed(Path::new("/home/u/src/Mendy Cad/target/release/mendy-cad"), Some(Path::new("/home/u"))), None);
        if cfg!(target_os = "linux") {
            assert_eq!(how_installed(Path::new("/home/u/.local/bin/mendy-cad"), Some(Path::new("/home/u"))), Some(How::Installed));
            // A folder that is not the unpacked package.
            assert_eq!(how_installed(Path::new("/usr/bin/mendy-cad"), Some(Path::new("/home/u"))), None);
        }
    }
}
