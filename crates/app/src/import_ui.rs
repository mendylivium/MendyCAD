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
    let e = ext(name);
    if let Some((_, program, how)) = CLOSED.iter().find(|c| c.0 == e) {
        let convert = path.filter(|_| converter(program).is_some()).map(|p| (p.to_path_buf(), *program));
        return Err(closed(cad, name, program, how, convert));
    }
    let bytes = bytes?;
    if DRAWINGS.contains(&e.as_str()) {
        let bytes = if e == "dwg" { dwg(path)? } else { bytes };
        return sketch(cad, name, &bytes);
    }
    let i = mendy_kernel::import::read(&e, &bytes)?;
    fresh(cad, name);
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
    Ok(format!("{s}, {} faces.", i.faces))
}

fn fresh(cad: &mut Cad, name: &str) {
    commands::reset_doc(cad);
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
    let mut t = format!("{name}: {} lines and curves in a sketch on the Front Plane", r.count);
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
    let text = format!("{name} is a file of {program}. Its format is secret, and only {program} reads it.\n\nOpen it there and save it as STEP, which Mendy CAD opens with exact geometry:\n\n        {how}\n\nThe features are not in a STEP file, only the finished body.{can}");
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
struct Temp(PathBuf);

impl Temp {
    fn new() -> Result<Temp, String> {
        use std::hash::{BuildHasher, Hasher};
        let n = std::hash::RandomState::new().build_hasher().finish();
        let p = std::env::temp_dir().join(format!("mendy-import-{n:016x}"));
        std::fs::create_dir(&p).map_err(|e| e.to_string())?;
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
    let own = ["mendy", "mendyasm", "mendydrw"].contains(&ext(&name).as_str());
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
            cad.set_status(e);
        }
    }
}
