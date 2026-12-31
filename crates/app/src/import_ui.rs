//! Opening files of other programs.

use std::path::{Path, PathBuf};

use bevy_egui::egui;
use mendy_document::extra::Extra;
use mendy_document::import::{CLOSED, DRAWINGS, dxf, ext};
use mendy_document::*;

use crate::commands::{self, ViewRequest};
use crate::state::Cad;

/// Something to be told in a window of its own.
#[derive(Clone, Debug)]
pub struct Notice {
    pub title: String,
    pub text: String,
    /// A file that a program on this computer could convert.
    pub convert: Option<(PathBuf, &'static str)>,
}

fn stem(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    base.rsplit_once('.').map_or(base, |x| x.0).to_string()
}

/// Open it as a new part. The present document is closed only if this works.
pub fn open(cad: &mut Cad, name: &str, path: Option<&Path>, bytes: Result<Vec<u8>, String>) -> Result<String, String> {
    match prepare(cad, name, path, bytes)? {
        Ready::Told(s) => Ok(s),
        Ready::Read(e, bytes) => {
            let i = crate::reader::read(&e, &bytes, mesh_fit(), &Default::default())?;
            Ok(adopt(cad, name, i))
        }
    }
}

/// Tools > Options > Import: surfaces recognized in meshes, within this.
fn mesh_fit() -> Option<f64> {
    let p = crate::prefs::get();
    p.mesh_fit.then_some(p.mesh_tol)
}

/// What `open` finds before the slow part.
enum Ready {
    /// Done already (a drawing).
    Told(String),
    /// To be read by the kernel: the kind and the bytes.
    Read(String, Vec<u8>),
}

fn prepare(cad: &mut Cad, name: &str, path: Option<&Path>, bytes: Result<Vec<u8>, String>) -> Result<Ready, String> {
    let e = ext(name);
    if let Some((_, program, how)) = CLOSED.iter().find(|c| c.0 == e) {
        let convert = path.filter(|_| converter(program).is_some()).map(|p| (p.to_path_buf(), *program));
        return Err(closed(cad, name, program, how, convert));
    }
    let bytes = bytes?;
    if DRAWINGS.contains(&e.as_str()) {
        let bytes = if e == "dwg" { dwg(path)? } else { bytes };
        return sketch(cad, name, &bytes).map(Ready::Told);
    }
    Ok(Ready::Read(e, bytes))
}

/// The part made of what the kernel read.
fn adopt(cad: &mut Cad, name: &str, i: mendy_kernel::import::Imported) -> String {
    fresh(cad, name);
    cad.opening = true;
    if let Some(c) = i.color {
        cad.doc.color = c;
    }
    cad.doc.add_feature(FeatureKind::Extra(Extra::Imported { file: name.to_string(), data: i.data }));
    cad.undo.clear();
    let solids = i.bodies - i.surfaces;
    let mut s = format!("{name}: {solids} solid bod{}", if solids == 1 { "y" } else { "ies" });
    if i.surfaces > 0 {
        s += &format!(" and {} open surface(s), which cannot be used as solids", i.surfaces);
    }
    format!("{s}, {} faces.", i.faces)
}

/// A file being read on another thread (desktop): the window keeps drawing,
/// with how long it has taken, and Cancel answers.
pub struct Reading {
    name: String,
    rx: std::sync::mpsc::Receiver<Result<mendy_kernel::import::Imported, String>>,
    watch: mendy_kernel::import::Watch,
    /// Its window: put back if the build of another document ends meanwhile.
    shown: crate::state::Loading,
}

impl Drop for Reading {
    fn drop(&mut self) {
        // Given up: the reading ends as well.
        self.watch.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// As `open`, with the reading on another thread where there is one; how it
/// went is told when it is done (`poll`).
pub fn open_later(cad: &mut Cad, name: &str, path: Option<&Path>, bytes: Result<Vec<u8>, String>) {
    let (e, bytes) = match prepare(cad, name, path, bytes) {
        Ok(Ready::Read(e, b)) => (e, b),
        Ok(Ready::Told(s)) => return tell(cad, Ok(s)),
        Err(e) => return tell(cad, Err(e)),
    };
    if crate::platform::WEB {
        let r = mendy_kernel::import::read_with(&e, &bytes, mesh_fit()).map(|i| adopt(cad, name, i));
        return tell(cad, r);
    }
    let fitting = mendy_document::import::MESHES.contains(&e.as_str()) && mesh_fit().is_some();
    let watch = mendy_kernel::import::Watch::default();
    let w = watch.clone();
    let shown = (fitting || crate::reader::apart(&e)).then(|| watch.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("import".into()).spawn(move || {
        let _ = tx.send(crate::reader::read(&e, &bytes, mesh_fit(), &w));
        crate::platform::wake();
    });
    if let Err(e) = spawned {
        return tell(cad, Err(e.to_string()));
    }
    let window = crate::state::Loading { title: format!("Importing {name}"), step: if fitting { "Reading the mesh and recognizing its surfaces…".into() } else { "Reading the file and making its faces into solids…".into() }, opening: true, since: Some(bevy::platform::time::Instant::now()), watch: shown, ..Default::default() };
    *cad.reading.lock().unwrap_or_else(|e| e.into_inner()) = Some(Reading { name: name.to_string(), rx, watch, shown: window.clone() });
    cad.home = false;
    cad.loading = Some(window);
}

/// A file read on another thread: made into a part when it is done.
pub fn poll(mut cad: bevy::prelude::ResMut<Cad>) {
    told_so_far(&mut cad);
    // (Kept in the program's state: this may run on another thread each time.)
    let done = (|| {
        let mut r = cad.reading.lock().unwrap_or_else(|e| e.into_inner());
        let reading = r.as_ref()?;
        // Cancelled: the start page came back.
        if cad.home {
            *r = None;
            return None;
        }
        match reading.rx.try_recv() {
            Ok(res) => r.take().map(|x| (x.name.clone(), res)),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => r.take().map(|x| (x.name.clone(), Err("The file could not be read.".to_string()))),
        }
    })();
    let Some((name, res)) = done else {
        // Given on the command line, it is read while the first empty part is built.
        if cad.loading.is_none() {
            let still = cad.reading.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|r| r.shown.clone());
            if still.is_some() {
                cad.loading = still;
            }
        }
        return;
    };
    cad.loading = None;
    if res.as_ref().is_err_and(|e| e == mendy_kernel::import::CANCELLED) {
        cad.home = true;
        return cad.set_status("Opening was cancelled.");
    }
    let told = res.map(|i| adopt(&mut cad, &name, i));
    if told.is_err() {
        cad.home = true;
    }
    tell(&mut cad, told);
}

fn fresh(cad: &mut Cad, name: &str) {
    commands::fresh_doc(cad);
    cad.doc = Document::new(&stem(name));
    let p = crate::prefs::get();
    (cad.doc.units, cad.doc.color) = (p.units, p.part);
    cad.dirty_file = true;
    cad.needs_rebuild = true;
    cad.view_requests.push(ViewRequest::Fit);
}

fn sketch(cad: &mut Cad, name: &str, bytes: &[u8]) -> Result<String, String> {
    let r = dxf::read(bytes)?;
    fresh(cad, name);
    let mut s = r.sketch;
    s.solve();
    let id = cad.doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    cad.doc.rename_feature(id, &stem(name));
    cad.undo.clear();
    cad.view_requests = vec![ViewRequest::Std(crate::camera::StdView::Front), ViewRequest::Fit];
    let mut t = format!("{name}: {} lines and curves{} in a sketch on the Front Plane", r.count, if r.texts > 0 { format!(" and {} texts", r.texts) } else { String::new() });
    if r.fixed {
        t += ", fixed, because there are many";
    }
    if !r.skipped.is_empty() {
        let l: Vec<String> = r.skipped.iter().map(|(k, n)| format!("{n} {}", k.to_lowercase())).collect();
        t += &format!(". Left out: {}", l.join(", "));
    }
    Ok(t + ".")
}

fn closed(cad: &mut Cad, name: &str, program: &str, how: &str, convert: Option<(PathBuf, &'static str)>) -> String {
    let can = if convert.is_some() { format!("\n\n{program} is installed on this computer: it can do that now.") } else { String::new() };
    let plugin = if crate::platform::WEB { "" } else { "\n\nA plugin can open such files as well, with a program you have that reads them: see Tools > Options > Plugins." };
    let text = format!("{name} is a file of {program}. Its format is secret, and only {program} reads it.\n\nOpen it there and save it as STEP, which Mendy CAD opens with exact geometry:\n\n        {how}\n\nThe features are not in a STEP file, only the finished body.{can}{plugin}");
    cad.notice = Some(Notice { title: "A file of another program".into(), text, convert });
    format!("{name} can only be opened by {program}. Save it there as STEP: {how}")
}

fn run(mut c: std::process::Command, secs: u64) -> Result<(), String> {
    let nothing = std::process::Stdio::null;
    let mut child = c.stdin(nothing()).stdout(nothing()).stderr(nothing()).spawn().map_err(|e| e.to_string())?;
    let t = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(()),
            Ok(None) if t.elapsed().as_secs() > secs => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The converter took too long.".into());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// A folder of our own, gone when it is not needed any more.
pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Result<Temp, String> {
        use std::hash::{BuildHasher, Hasher};
        let n = std::hash::RandomState::new().build_hasher().finish();
        let p = std::env::temp_dir().join(format!("mendy-import-{n:016x}"));
        let mut make = std::fs::DirBuilder::new();
        // (For this user only.)
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
        make.create(&p).map_err(|e| e.to_string())?;
        Ok(Temp(p))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn program(names: &[&str]) -> Option<PathBuf> {
    let dirs = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    // Not from a folder that is merely the present one.
    let dirs = dirs.into_iter().filter(|d| d.is_absolute());
    let mut all: Vec<PathBuf> = dirs.flat_map(|d| names.iter().map(move |n| d.join(n)).collect::<Vec<_>>()).collect();
    // Its version is a part of the name of its folder.
    if let Ok(l) = std::fs::read_dir(r"C:\Program Files\ODA") {
        all.extend(l.flatten().map(|f| f.path().join("ODAFileConverter.exe")));
    }
    all.into_iter().find(|p| p.is_file())
}

/// A DWG file as DXF, by a program that can do this.
fn dwg(path: Option<&Path>) -> Result<Vec<u8>, String> {
    const HOW: &str = "DWG is a secret format of AutoCAD. Save the drawing as DXF there (File > Save As > DXF) and open that, or install a converter: LibreDWG (dwg2dxf) or the free ODA File Converter.";
    if crate::platform::WEB {
        return Err(HOW.into());
    }
    let path = path.ok_or(HOW)?;
    let t = Temp::new()?;
    let out = t.0.join("out.dxf");
    if let Some(p) = program(&["dwg2dxf", "dwg2dxf.exe"]) {
        let mut c = std::process::Command::new(p);
        c.arg("-y").arg("-o").arg(&out).arg(path);
        run(c, 120)?;
    } else if let Some(p) = program(&["ODAFileConverter", "ODAFileConverter.exe"]) {
        // It converts folders.
        let (from, to) = (t.0.join("in"), t.0.join("made"));
        std::fs::create_dir(&from).and_then(|_| std::fs::create_dir(&to)).and_then(|_| std::fs::copy(path, from.join("out.dwg"))).map_err(|e| e.to_string())?;
        let mut c = std::process::Command::new(p);
        c.args([&from, &to]).args(["ACAD2018", "DXF", "0", "1"]);
        run(c, 180)?;
        let _ = std::fs::rename(to.join("out.dxf"), &out);
    } else {
        return Err(HOW.into());
    }
    std::fs::read(out).map_err(|_| "The converter could not read this DWG file.".into())
}

/// Can this program be asked to convert? Only where it runs.
fn converter(program: &str) -> Option<&'static str> {
    if !cfg!(windows) {
        return None;
    }
    let (class, script) = match program {
        "SolidWorks" => ("SldWorks.Application", SOLIDWORKS),
        "Autodesk Inventor" => ("Inventor.Application", INVENTOR),
        _ => return None,
    };
    let c = std::process::Command::new("reg").args(["query", &format!(r"HKCR\{class}\CLSID")]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    c.is_ok_and(|s| s.success()).then_some(script)
}

// The file names come as variables of the environment: so they are never a
// part of the program.
const SOLIDWORKS: &str = r#"
$ErrorActionPreference = 'Stop'
$app = New-Object -ComObject SldWorks.Application
$kind = if ($env:MENDY_IN -match '\.sldasm$') { 2 } else { 1 }
$e = 0; $w = 0
$doc = $app.OpenDoc6($env:MENDY_IN, $kind, 3, '', [ref]$e, [ref]$w)
if ($doc) { [void]$doc.SaveAs3($env:MENDY_OUT, 0, 1); $app.CloseDoc($doc.GetTitle()) }
"#;
const INVENTOR: &str = r#"
$ErrorActionPreference = 'Stop'
$app = New-Object -ComObject Inventor.Application
$app.SilentOperation = $true
$doc = $app.Documents.Open($env:MENDY_IN, $false)
$doc.SaveAs($env:MENDY_OUT, $true)
$doc.Close($true)
"#;

fn convert(path: &Path, by: &str) -> Result<Vec<u8>, String> {
    let script = converter(by).ok_or("That program is not installed here.")?;
    let t = Temp::new()?;
    let out = t.0.join("out.step");
    let mut c = std::process::Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", script]).env("MENDY_IN", path).env("MENDY_OUT", &out);
    run(c, 300)?;
    std::fs::read(out).map_err(|_| format!("{by} did not convert the file."))
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(n) = cad.notice.clone() else { return };
    let (mut ok, mut go) = (false, false);
    crate::prompt::modal(ctx, "notice", &n.title, 460.0, |ui| {
        ui.add(egui::Label::new(n.text.as_str()).wrap());
        ui.add_space(10.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ok = crate::prompt::button(ui, "OK", n.convert.is_none());
            if let Some((_, by)) = &n.convert {
                go = crate::prompt::button(ui, &format!("Convert with {by}"), true);
            }
        });
    });
    if ok || go || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cad.notice = None;
    }
    if let (true, Some((path, by))) = (go, &n.convert) {
        let name = format!("{}.step", stem(&path.to_string_lossy()));
        let done = convert(path, by).and_then(|b| self::open(cad, &name, None, Ok(b)));
        tell(cad, done);
    }
}

/// A file that was dropped on the window.
pub fn dropped(mut files: bevy::prelude::MessageReader<bevy::window::FileDragAndDrop>, mut cad: bevy::prelude::ResMut<Cad>) {
    let mut last = None;
    for f in files.read() {
        if let bevy::window::FileDragAndDrop::DroppedFile { path_buf, .. } = f {
            last = Some(path_buf.clone());
        }
    }
    if let Some(p) = last {
        drop_file(&mut cad, p);
    }
}

pub fn drop_file(cad: &mut Cad, path: PathBuf) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let own = mendy_document::files::kind(&name).is_some();
    if !own && !mendy_document::import::foreign(&name) {
        cad.set_status(format!("{name} is not a file that Mendy CAD can open."));
    } else if commands::confirm_discard(cad, crate::prompt::Next::Drop(path.clone())) {
        let text = if own { std::fs::read_to_string(&path).map_err(|e| e.to_string()) } else { Ok(String::new()) };
        commands::part_opened(cad, crate::platform::Opened { pick: crate::platform::Pick::Part, name, path: Some(path), text, bytes: None });
    }
}

/// How it went.
pub fn tell(cad: &mut Cad, r: Result<String, String>) {
    match r {
        Ok(s) => cad.set_status(s),
        Err(e) => {
            if cad.notice.is_none() {
                cad.notice = Some(Notice { title: "The file could not be opened".into(), text: e.clone(), convert: None });
            }
            cad.set_status(e.split("\n\n").next().unwrap_or_default());
        }
    }
}

// ---- Tools > Convert Mesh ----

/// The imported bodies of the part: what Convert Mesh works on.
fn imported(cad: &Cad) -> Vec<(FeatureId, mendy_document::import::Blob)> {
    cad.doc
        .features
        .iter()
        .filter(|f| !f.suppressed)
        .filter_map(|f| match &f.kind {
            FeatureKind::Extra(Extra::Imported { data, .. }) => Some((f.id, data.clone())),
            _ => None,
        })
        .collect()
}

/// Tools > Convert Mesh: its window, with the tolerance of the last time.
pub fn start_convert(cad: &mut Cad) {
    if cad.in_assembly() || imported(cad).is_empty() {
        cad.set_status("Convert Mesh works on an imported body: open an STL, OBJ or 3MF file first (File > Open).");
        return;
    }
    cad.convert_mesh = Some(crate::prefs::get().mesh_tol);
}

/// Each imported body converted, or why not.
pub type Converted = Vec<(FeatureId, Result<(mendy_kernel::import::Imported, usize, Vec<String>), String>)>;

fn convert_all(list: Vec<(FeatureId, mendy_document::import::Blob)>, tol: f64, w: &mendy_kernel::import::Watch) -> Converted {
    let mut out = vec![];
    for (id, data) in list {
        let r = mendy_kernel::import::solids(&data).and_then(|s| mendy_kernel::import::convert_watched(&s, tol, w));
        let stop = r.as_ref().is_err_and(|e| e == mendy_kernel::import::CANCELLED);
        out.push((id, r));
        if stop {
            break;
        }
    }
    out
}

/// How far the work being watched has got, in its window.
fn told_so_far(cad: &mut Cad) {
    let Some(l) = cad.loading.as_mut() else { return };
    let Some(w) = &l.watch else { return };
    let now = w.now();
    if w.stopped() {
        l.step = "Stopping…".into();
    } else if !now.is_empty() && now != l.step {
        l.step = now;
    }
}

pub fn convert_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut tol) = cad.convert_mesh else { return };
    let (mut ok, mut cancel) = (false, false);
    crate::prompt::modal(ctx, "convert_mesh", "Convert Mesh", 420.0, |ui| {
        ui.add(egui::Label::new("Finds the planes, cylinders, cones, spheres and tori in the triangles of the imported bodies, and makes the bodies of those faces: holes become round, and faces can be selected, dimensioned and filleted.").wrap());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Tolerance");
            ui.add(egui::DragValue::new(&mut tol).update_while_editing(false).range(0.001..=5.0).speed(0.005).suffix(" mm"))
                .on_hover_text("How far the triangles may be from the surfaces found. Raise it for a coarse mesh.");
        });
        ui.add_space(4.0);
        ui.add(egui::Label::new(egui::RichText::new("A body that is open, or several bodies in one, is left as triangles.").weak()).wrap());
        ui.add_space(10.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            cancel = crate::prompt::button(ui, "Cancel", false);
            ok = crate::prompt::button(ui, "OK", true);
        });
    });
    cad.convert_mesh = Some(tol);
    if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cad.convert_mesh = None;
    } else if ok || ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
        cad.convert_mesh = None;
        let mut p = crate::prefs::get();
        if p.mesh_tol != tol {
            p.mesh_tol = tol;
            let _ = crate::prefs::set(p);
        }
        run_convert(cad, tol);
    }
}

/// Convert Mesh at once (AI tools): what it did, or why nothing.
pub fn convert_now(cad: &mut Cad, tol: f64) -> Result<String, String> {
    if !(tol.is_finite() && tol > 0.0) {
        return Err("The tolerance must be a positive length in mm.".into());
    }
    let list = imported(cad);
    if cad.in_assembly() || list.is_empty() {
        return Err("There is no imported body in this part: open an STL, OBJ or 3MF file first.".into());
    }
    if converted(cad, convert_all(list, tol, &Default::default())) {
        Ok(cad.status.clone())
    } else {
        cad.notice = None;
        Err(cad.status.clone())
    }
}

fn run_convert(cad: &mut Cad, tol: f64) {
    let list = imported(cad);
    if crate::platform::WEB {
        let done = convert_all(list, tol, &Default::default());
        converted(cad, done);
        return;
    }
    let watch = mendy_kernel::import::Watch::default();
    let w = watch.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("convert mesh".into()).spawn(move || {
        let _ = tx.send(convert_all(list, tol, &w));
        crate::platform::wake();
    });
    if let Err(e) = spawned {
        return cad.set_status(e.to_string());
    }
    *cad.converting.lock().unwrap_or_else(|e| e.into_inner()) = Some(rx);
    cad.loading = Some(crate::state::Loading { title: "Convert Mesh".into(), step: "Recognizing the surfaces in the triangles…".into(), since: Some(bevy::platform::time::Instant::now()), watch: Some(watch), ..Default::default() });
}

/// Convert Mesh done on another thread: its bodies put in the part.
pub fn poll_convert(mut cad: bevy::prelude::ResMut<Cad>) {
    told_so_far(&mut cad);
    let done = (|| {
        let mut c = cad.converting.lock().unwrap_or_else(|e| e.into_inner());
        let r = match c.as_ref()?.try_recv() {
            Ok(done) => Some(done),
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(vec![]),
        };
        *c = None;
        r
    })();
    let Some(done) = done else { return };
    // Closing the window may have taken its window away already.
    if cad.loading.as_ref().is_some_and(|l| l.watch.is_some()) {
        cad.loading = None;
    }
    if done.iter().any(|d| d.1.as_ref().is_err_and(|e| e == mendy_kernel::import::CANCELLED)) {
        return cad.set_status("Convert Mesh was cancelled. The bodies are as they were.");
    }
    converted(&mut cad, done);
}

/// The converted bodies put in the part; false when none could be.
fn converted(cad: &mut Cad, done: Converted) -> bool {
    let (mut bodies, mut fitted, mut faces, mut why) = (0, 0, 0, vec![]);
    let changed: Vec<_> = done
        .into_iter()
        .filter_map(|(id, r)| match r {
            Ok((i, n, w)) => {
                bodies += i.bodies;
                fitted += n;
                faces += i.faces;
                why.extend(w);
                (n > 0).then_some((id, i.data))
            }
            Err(e) => {
                why.push(e);
                None
            }
        })
        .collect();
    if changed.is_empty() {
        let text = format!("No body could be made of surfaces.\n\n{}", why.first().map_or("The conversion stopped.", String::as_str));
        cad.notice = Some(Notice { title: "Convert Mesh".into(), text, convert: None });
        cad.set_status(format!("Convert Mesh: no body could be made of surfaces. {}", why.first().map_or("", String::as_str)));
        return false;
    }
    cad.checkpoint();
    for (id, data) in changed {
        if let Some(f) = cad.doc.get_mut(id)
            && let FeatureKind::Extra(Extra::Imported { data: d, .. }) = &mut f.kind
        {
            *d = data;
        }
    }
    cad.dirty_file = true;
    cad.needs_rebuild = true;
    let mut s = format!("Convert Mesh: {fitted} of {bodies} bod{} made of surfaces, {faces} faces.", if bodies == 1 { "y" } else { "ies" });
    if let Some(w) = why.first() {
        s += &format!(" The rest stay triangles: {w}");
    }
    cad.set_status(s);
    true
}

#[cfg(test)]
mod thread_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// A file given on the command line is opened on one thread, and looked
    /// for on whichever thread runs `poll`.
    #[test]
    fn a_file_read_is_found_from_any_thread() {
        let p = [[0, 0, 0], [20, 0, 0], [0, 20, 0], [0, 0, 20]];
        let mut stl = "solid t\n".to_string();
        for t in [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]] {
            stl += "facet normal 0 0 0\nouter loop\n";
            t.iter().for_each(|i: &usize| stl += &format!("vertex {} {} {}\n", p[*i][0], p[*i][1], p[*i][2]));
            stl += "endloop\nendfacet\n";
        }
        stl += "endsolid\n";
        let mut world = bevy::prelude::World::new();
        world.init_resource::<Cad>();
        open_later(&mut world.resource_mut::<Cad>(), "t.stl", None, Ok(stl.into_bytes()));
        assert!(world.resource::<Cad>().loading.is_some());
        // The build of another part ends: the window comes back.
        world.resource_mut::<Cad>().loading = None;
        world.run_system_once(poll).unwrap();
        let cad = world.resource::<Cad>();
        assert_eq!(cad.loading.is_some(), cad.reading.lock().unwrap().is_some());
        let mut world = std::thread::spawn(move || {
            for _ in 0..600 {
                world.run_system_once(poll).unwrap();
                if world.resource::<Cad>().loading.is_none() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            world
        })
        .join()
        .unwrap();
        assert!(world.resource::<Cad>().loading.is_none(), "still being read");
        assert!(!world.resource_mut::<Cad>().doc.features.is_empty());
    }
}
