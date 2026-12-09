//! Plugins: programs of their own that Mendy runs with the model.
//!
//! A plugin is a folder in `<config>/plugins/` with a `plugin.json`:
//!
//! ```json
//! { "name": "Laser Nesting", "version": "1.0", "about": "...",
//!   "run": ["python3", "nest.py"],
//!   "commands": [{ "id": "nest", "title": "Nest for Laser", "menu": "Post Process",
//!                  "format": "stl", "about": "..." }] }
//! ```
//!
//! A command writes the model to a file in the asked format, starts the
//! program in the plugin's folder and sends it one line of JSON on stdin:
//! `{"command", "input", "format", "units", "document", "work_dir", "plugin_dir"}`.
//! The program answers with lines of JSON on stdout:
//! `{"progress": 0.4, "message": "..."}` while it works, then
//! `{"ok": true, "message": "...", "files": ["..."]}` or `{"error": "..."}`.
//! Other lines are kept as its log. Nothing runs in the browser.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy_egui::egui;
use serde::Deserialize;

use crate::commands::{Format, KernelRes};
use crate::state::Cad;

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub about: String,
    /// The program and its arguments; a relative program is first looked
    /// for in the plugin's folder.
    pub run: Vec<String>,
    #[serde(default)]
    pub commands: Vec<PluginCommand>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PluginCommand {
    pub id: String,
    pub title: String,
    /// "Post Process" or "Tools" (the default).
    #[serde(default)]
    pub menu: String,
    /// "3mf", "stl", "step" or "obj"; empty: no file is written.
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub about: String,
}

impl PluginCommand {
    pub fn post_process(&self) -> bool {
        self.menu.eq_ignore_ascii_case("post process")
    }

    fn format(&self) -> Result<Option<Format>, String> {
        Ok(Some(match self.format.to_lowercase().as_str() {
            "" | "none" => return Ok(None),
            "3mf" => Format::ThreeMf,
            "stl" => Format::Stl,
            "step" | "stp" => Format::Step,
            "obj" => Format::Obj,
            f => return Err(format!("the format \"{f}\" is not known (3mf, stl, step or obj)")),
        }))
    }
}

#[derive(Clone, Debug)]
pub struct Plugin {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

/// A plugin folder that could not be read, and why.
#[derive(Clone, Debug)]
pub struct Broken {
    pub dir: PathBuf,
    pub why: String,
}

#[derive(Default)]
struct Found {
    read: bool,
    plugins: Vec<Plugin>,
    broken: Vec<Broken>,
}

thread_local! {
    static FOUND: RefCell<Found> = RefCell::default();
    static ASKED: RefCell<Option<(usize, usize)>> = const { RefCell::new(None) };
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
}

/// Where plugins are put.
pub fn folder() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("plugins"))
}

/// The plugins in a folder, sorted by name, and the folders that are not.
pub fn read_folder(dir: &Path) -> (Vec<Plugin>, Vec<Broken>) {
    let (mut plugins, mut broken) = (vec![], vec![]);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (plugins, broken);
    };
    for e in entries.flatten() {
        let dir = e.path();
        let file = dir.join("plugin.json");
        if !file.is_file() {
            continue;
        }
        let read = std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Manifest>(&t).map_err(|e| e.to_string()));
        match read {
            Ok(m) if m.run.is_empty() => broken.push(Broken { dir, why: "\"run\" names no program".into() }),
            Ok(m) => match m.commands.iter().find_map(|c| c.format().err()) {
                Some(why) => broken.push(Broken { dir, why }),
                None => plugins.push(Plugin { dir, manifest: m }),
            },
            Err(why) => broken.push(Broken { dir, why }),
        }
    }
    plugins.sort_by_key(|p| p.manifest.name.to_lowercase());
    broken.sort_by(|a, b| a.dir.cmp(&b.dir));
    (plugins, broken)
}

fn with_found<R>(f: impl FnOnce(&Found) -> R) -> R {
    FOUND.with(|found| {
        let mut found = found.borrow_mut();
        if !found.read {
            found.read = true;
            if let Some(dir) = folder() {
                (found.plugins, found.broken) = read_folder(&dir);
            }
        }
        f(&found)
    })
}

pub fn plugins() -> Vec<Plugin> {
    with_found(|f| f.plugins.clone())
}

/// Reads the folder again.
pub fn reload() {
    FOUND.with(|f| f.borrow_mut().read = false);
}

/// The menu rows of the plugins' commands for one menu; true when one was chosen.
pub fn menu_items(ui: &mut egui::Ui, post_process: bool) -> bool {
    let mut chosen = false;
    for (p, plugin) in plugins().iter().enumerate() {
        for (c, cmd) in plugin.manifest.commands.iter().enumerate() {
            if cmd.post_process() != post_process {
                continue;
            }
            let tip = if cmd.about.is_empty() { format!("Plugin: {}", plugin.manifest.name) } else { format!("{}\nPlugin: {}", cmd.about, plugin.manifest.name) };
            if crate::icons::menu_item_on(ui, !busy(), &cmd.title).on_hover_text(tip).clicked() {
                ASKED.with(|a| *a.borrow_mut() = Some((p, c)));
                chosen = true;
                ui.close();
            }
        }
    }
    chosen
}

/// Whether some plugin has a command for this menu.
pub fn has_items(post_process: bool) -> bool {
    with_found(|f| f.plugins.iter().any(|p| p.manifest.commands.iter().any(|c| c.post_process() == post_process)))
}

// ---- running ----

/// What the program said so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub progress: Option<f32>,
    pub message: String,
    pub log: Vec<String>,
    pub done: Option<Result<Done, String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub message: String,
    pub files: Vec<PathBuf>,
}

impl Said {
    /// One line of the program's output.
    pub fn line(&mut self, line: &str, work: &Path) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        let Ok(serde_json::Value::Object(o)) = serde_json::from_str::<serde_json::Value>(line) else {
            self.log.push(line.to_string());
            return;
        };
        let text = |k: &str| o.get(k).and_then(|v| v.as_str()).map(str::to_string);
        if let Some(p) = o.get("progress").and_then(|v| v.as_f64()) {
            self.progress = Some(p.clamp(0.0, 1.0) as f32);
        }
        if let Some(e) = text("error") {
            self.done = Some(Err(e));
            return;
        }
        if let Some(m) = text("message") {
            self.message = m;
        }
        if o.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            let files = o.get("files").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|f| f.as_str()).map(|f| work.join(f)).collect()).unwrap_or_default();
            self.done = Some(Ok(Done { message: self.message.clone(), files }));
        }
    }

    /// The program has ended with this status.
    pub fn ended(&mut self, status: Result<std::process::ExitStatus, String>, cancelled: bool) {
        if cancelled {
            self.done = Some(Err("Cancelled.".into()));
            return;
        }
        if self.done.is_some() {
            return;
        }
        let tail = self.log.iter().rev().take(6).rev().cloned().collect::<Vec<_>>().join("\n");
        self.done = Some(match status {
            Ok(s) if s.success() => Ok(Done { message: if self.message.is_empty() { "Done.".into() } else { self.message.clone() }, files: vec![] }),
            Ok(s) => Err(format!("The program ended with {s}.{}", if tail.is_empty() { String::new() } else { format!("\n\n{tail}") })),
            Err(e) => Err(e),
        });
    }
}

/// The program started for a request; its words go into `said`.
pub struct Running {
    pub said: Arc<Mutex<Said>>,
    child: Arc<Mutex<Option<Child>>>,
    cancelled: Arc<Mutex<bool>>,
}

impl Running {
    pub fn cancel(&self) {
        *self.cancelled.lock().unwrap() = true;
        if let Some(c) = self.child.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
        // A program it started may keep the output open a while yet.
        self.said.lock().unwrap().done = Some(Err("Cancelled.".into()));
    }

    pub fn said(&self) -> Said {
        self.said.lock().unwrap().clone()
    }
}

/// The program of a plugin: a relative one found in its folder first.
fn program(plugin: &Plugin) -> PathBuf {
    let p = PathBuf::from(&plugin.manifest.run[0]);
    let own = plugin.dir.join(&p);
    if p.is_relative() && p.components().count() > 1 || own.is_file() { own } else { p }
}

/// Starts the program of a plugin with a request; the work goes on a thread.
pub fn start(plugin: &Plugin, request: &serde_json::Value, work: &Path) -> Result<Running, String> {
    let mut cmd = Command::new(program(plugin));
    cmd.args(&plugin.manifest.run[1..]).current_dir(&plugin.dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    let mut child = cmd.spawn().map_err(|e| format!("{} could not be started: {e}", plugin.manifest.run[0]))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let out = child.stdout.take().ok_or("no stdout")?;
    let err = child.stderr.take().ok_or("no stderr")?;
    let line = request.to_string();
    // A program that does not read its input must not hold the rest up.
    std::thread::spawn(move || {
        let _ = writeln!(stdin, "{line}");
    });
    let said = Arc::new(Mutex::new(Said::default()));
    let child = Arc::new(Mutex::new(Some(child)));
    let cancelled = Arc::new(Mutex::new(false));
    {
        let said = said.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                said.lock().unwrap().log.push(l);
            }
        });
    }
    {
        let (said, child, cancelled, work) = (said.clone(), child.clone(), cancelled.clone(), work.to_path_buf());
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                said.lock().unwrap().line(&l, &work);
            }
            let status = child.lock().unwrap().take().map(|mut c| c.wait().map_err(|e| e.to_string())).unwrap_or_else(|| Err("lost".into()));
            let cancelled = *cancelled.lock().unwrap();
            said.lock().unwrap().ended(status, cancelled);
        });
    }
    Ok(Running { said, child, cancelled })
}

struct Job {
    title: String,
    run: Running,
    work: PathBuf,
}

pub fn busy() -> bool {
    JOB.with(|j| j.borrow().is_some())
}

/// A new folder for the files of one run.
fn work_dir() -> Result<PathBuf, String> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = std::env::temp_dir().join("mendy-plugins").join(format!("{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn file_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '_' }).collect();
    if n.trim().is_empty() { "Model".into() } else { n }
}

/// A chosen command: the model is written and the plugin started.
pub fn system(mut cad: ResMut<Cad>, kernel: NonSend<KernelRes>) {
    let Some((p, c)) = ASKED.with(|a| a.borrow_mut().take()) else {
        return;
    };
    let Some(plugin) = plugins().get(p).cloned() else {
        return;
    };
    let cmd = plugin.manifest.commands[c].clone();
    if let Err(e) = run(&mut cad, &kernel, &plugin, &cmd) {
        cad.notice = Some(crate::import_ui::Notice { title: cmd.title.clone(), text: e, convert: None });
    }
}

fn run(cad: &mut Cad, kernel: &KernelRes, plugin: &Plugin, cmd: &PluginCommand) -> Result<(), String> {
    if busy() || crate::commands::wait_for_build(cad) {
        return Ok(());
    }
    if cad.sketch.is_some() || cad.pm.is_some() || cad.needs_rebuild {
        cad.set_status("Finish the current sketch or command first.");
        return Ok(());
    }
    let work = work_dir()?;
    let format = cmd.format()?;
    let input = match format {
        Some(f) => {
            let bytes = crate::commands::export_bytes(cad, &kernel.0, f)?;
            let path = work.join(format!("{}.{}", file_name(&cad.doc.name), f.ext()));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            Some(path)
        }
        None => None,
    };
    let request = serde_json::json!({
        "command": cmd.id,
        "input": input,
        "format": format.map(|f| f.ext()),
        "units": "mm",
        "document": cad.doc.name,
        "work_dir": work,
        "plugin_dir": plugin.dir,
        "mendy_version": env!("CARGO_PKG_VERSION"),
    });
    let run = start(plugin, &request, &work)?;
    JOB.with(|j| *j.borrow_mut() = Some(Job { title: cmd.title.clone(), run, work }));
    cad.set_status(format!("{}: running {}...", cmd.title, plugin.manifest.name));
    Ok(())
}

/// The window of a running plugin, and of its answer.
pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some((title, said, work)) = JOB.with(|j| j.borrow().as_ref().map(|j| (j.title.clone(), j.run.said(), j.work.clone()))) else {
        return;
    };
    let mut close = false;
    egui::Window::new(&title).id(egui::Id::new("plugin_job")).collapsible(false).resizable(false).default_width(340.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(340.0);
        match &said.done {
            None => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if said.message.is_empty() { "Working..." } else { &said.message });
                });
                if let Some(p) = said.progress {
                    ui.add(egui::ProgressBar::new(p).show_percentage());
                }
                ui.add_space(4.0);
                if ui.button("Cancel").clicked() {
                    JOB.with(|j| {
                        if let Some(j) = j.borrow().as_ref() {
                            j.run.cancel();
                        }
                    });
                }
            }
            Some(Ok(done)) => {
                ui.label(&done.message);
                for f in &done.files {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).monospace());
                        if ui.small_button("Open").clicked() {
                            open(f);
                        }
                    });
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if !done.files.is_empty() && ui.button("Open Folder").clicked() {
                        open(done.files[0].parent().unwrap_or(&work));
                    }
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            }
            Some(Err(e)) => {
                ui.label(egui::RichText::new(e).color(egui::Color32::from_rgb(220, 70, 60)));
                if !said.log.is_empty() {
                    egui::CollapsingHeader::new("Output").id_salt("plugin_log").show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                            ui.label(egui::RichText::new(said.log.join("\n")).monospace().size(11.0));
                        });
                    });
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            }
        }
    });
    if let Some(done) = &said.done {
        if close {
            JOB.with(|j| *j.borrow_mut() = None);
        }
        let status = match done {
            Ok(d) if d.message.is_empty() => format!("{title}: done"),
            Ok(d) => format!("{title}: {}", d.message),
            Err(e) => format!("{title}: {}", e.lines().next().unwrap_or_default()),
        };
        if cad.status != status {
            cad.set_status(status);
        }
    }
}

/// Opens a file or folder in the program the system has for it.
pub fn open(path: &Path) {
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(path).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(path).spawn();
}

/// Options ▸ Plugins.
pub fn options_page(ui: &mut egui::Ui) {
    let Some(dir) = folder() else {
        ui.label("Plugins run only in the desktop program.");
        return;
    };
    let (plugins, broken) = with_found(|f| (f.plugins.clone(), f.broken.clone()));
    ui.horizontal(|ui| {
        ui.label("Folder");
        ui.label(egui::RichText::new(dir.display().to_string()).monospace().size(11.0));
    });
    ui.horizontal(|ui| {
        if ui.button("Open Folder").clicked() {
            let _ = std::fs::create_dir_all(&dir);
            open(&dir);
        }
        if ui.button("Reload").clicked() {
            reload();
        }
    });
    ui.add_space(6.0);
    if plugins.is_empty() && broken.is_empty() {
        ui.label(egui::RichText::new("No plugins. Put each plugin in a folder of its own here, with its plugin.json.").weak());
    }
    for p in &plugins {
        let m = &p.manifest;
        ui.label(egui::RichText::new(if m.version.is_empty() { m.name.clone() } else { format!("{}  {}", m.name, m.version) }).strong());
        if !m.about.is_empty() {
            ui.label(&m.about);
        }
        for c in &m.commands {
            let menu = if c.post_process() { "Post Process" } else { "Tools > Plugins" };
            ui.label(egui::RichText::new(format!("•  {}   ({menu})", c.title)).weak());
        }
        ui.add_space(4.0);
    }
    for b in &broken {
        let name = b.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        ui.label(egui::RichText::new(format!("{name}: {}", b.why)).color(egui::Color32::from_rgb(220, 70, 60)));
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new("A plugin is a program of its own. Mendy writes the model to a file, starts the program with a line of JSON and shows what it answers. Only add plugins you trust.").weak().size(11.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mendy-plugin-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn plugins_are_read_from_their_folders() {
        let root = temp("read");
        let good = root.join("nest");
        std::fs::create_dir_all(&good).unwrap();
        std::fs::write(good.join("plugin.json"), r#"{"name":"Nest","version":"1.0","run":["sh","nest.sh"],"commands":[{"id":"nest","title":"Nest for Laser","menu":"Post Process","format":"stl"},{"id":"count","title":"Count"}]}"#).unwrap();
        let bad = root.join("bad");
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(bad.join("plugin.json"), r#"{"name":"Bad","run":["x"],"commands":[{"id":"a","title":"A","format":"dwg"}]}"#).unwrap();
        std::fs::create_dir_all(root.join("not-a-plugin")).unwrap();
        let (plugins, broken) = read_folder(&root);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].manifest.name, "Nest");
        assert!(plugins[0].manifest.commands[0].post_process());
        assert!(!plugins[0].manifest.commands[1].post_process());
        assert_eq!(plugins[0].manifest.commands[0].format().unwrap(), Some(Format::Stl));
        assert_eq!(plugins[0].manifest.commands[1].format().unwrap(), None);
        assert_eq!(broken.len(), 1);
        assert!(broken[0].why.contains("dwg"), "{}", broken[0].why);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_answer_of_a_plugin_is_followed() {
        let work = Path::new("/work");
        let mut s = Said::default();
        s.line("starting up", work);
        s.line(r#"{"progress":0.5,"message":"Half"}"#, work);
        assert_eq!((s.progress, s.message.as_str(), s.done.is_none()), (Some(0.5), "Half", true));
        s.line(r#"{"ok":true,"message":"Nested 3 parts","files":["out.dxf","/abs/b.svg"]}"#, work);
        assert_eq!(s.log, vec!["starting up".to_string()]);
        let d = s.done.clone().unwrap().unwrap();
        assert_eq!(d.message, "Nested 3 parts");
        assert_eq!(d.files, vec![PathBuf::from("/work/out.dxf"), PathBuf::from("/abs/b.svg")]);
        let mut e = Said::default();
        e.line(r#"{"error":"No bodies"}"#, work);
        assert_eq!(e.done, Some(Err("No bodies".into())));
    }

    #[cfg(unix)]
    fn wait(r: &Running) -> Said {
        for _ in 0..500 {
            let s = r.said();
            if s.done.is_some() {
                return s;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the plugin did not end: {:?}", r.said());
    }

    #[cfg(unix)]
    fn script(name: &str, body: &str) -> Plugin {
        let dir = temp(name);
        std::fs::write(dir.join("run.sh"), body).unwrap();
        Plugin { dir, manifest: Manifest { name: name.into(), version: String::new(), about: String::new(), run: vec!["sh".into(), "run.sh".into()], commands: vec![] } }
    }

    #[cfg(unix)]
    #[test]
    fn a_plugin_program_is_run_with_the_request() {
        // Reads the request, writes a file next to the input and names it.
        let p = script("run", "read req\necho \"$req\" > got.json\necho '{\"progress\":0.5}'\necho hello >&2\ncp got.json out.json\necho '{\"ok\":true,\"message\":\"Copied\",\"files\":[\"'$(pwd)/out.json'\"]}'\n");
        let req = serde_json::json!({"command": "copy", "input": "/x/model.stl"});
        let r = start(&p, &req, &p.dir).unwrap();
        let s = wait(&r);
        let d = s.done.unwrap().unwrap();
        assert_eq!(d.message, "Copied");
        let got: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&d.files[0]).unwrap()).unwrap();
        assert_eq!(got, req);
        assert_eq!(s.progress, Some(0.5));
        let _ = std::fs::remove_dir_all(&p.dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_or_cancelled_plugin_says_so() {
        let p = script("fail", "echo 'something broke' >&2\nexit 3\n");
        let s = wait(&start(&p, &serde_json::json!({}), &p.dir).unwrap());
        let e = s.done.unwrap().unwrap_err();
        assert!(e.contains('3') && e.contains("something broke"), "{e}");
        let _ = std::fs::remove_dir_all(&p.dir);

        let p = script("slow", "sleep 30\n");
        let r = start(&p, &serde_json::json!({}), &p.dir).unwrap();
        r.cancel();
        assert_eq!(wait(&r).done, Some(Err("Cancelled.".into())));
        let _ = std::fs::remove_dir_all(&p.dir);
    }
}
