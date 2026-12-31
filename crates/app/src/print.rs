//! Post Process ▸ 3D Printing: the model goes to a slicer of the user's.
//! A window asks which one: Bambu Studio, OrcaSlicer, or any other the user
//! points to, are started with it; Prusa EasyPrint is a page of the browser,
//! where the file is uploaded.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, RichText, Stroke, pos2, vec2};
use mendy_document::DVec3;
use mendy_document::export::MeshBody;

use crate::commands::KernelRes;
use crate::platform;
use crate::state::Cad;

/// What is printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The whole part; an assembly without its screws and bought parts.
    Part,
    /// A body of the part, by its number.
    Body(usize),
    /// A component of the assembly: all of its bodies.
    Component(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slicer {
    Bambu,
    Orca,
    EasyPrint,
    /// Another, whose program the user chose.
    Custom,
}

/// Where EasyPrint is; it takes a file only as an upload there.
const EASY_PRINT: &str = "https://www.printables.com/slice";

impl Slicer {
    pub const ALL: [Slicer; 4] = [Slicer::Bambu, Slicer::Orca, Slicer::EasyPrint, Slicer::Custom];

    pub fn name(self) -> &'static str {
        match self {
            Slicer::Bambu => "Bambu Studio",
            Slicer::Orca => "OrcaSlicer",
            Slicer::EasyPrint => "Prusa EasyPrint",
            Slicer::Custom => "Custom",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Slicer::Bambu => Color32::from_rgb(0, 150, 60),
            Slicer::Orca => Color32::from_rgb(0, 137, 123),
            Slicer::EasyPrint => Color32::from_rgb(224, 88, 30),
            Slicer::Custom => Color32::from_rgb(84, 96, 116),
        }
    }

    /// Where it is downloaded.
    fn page(self) -> &'static str {
        match self {
            Slicer::Bambu => "https://bambulab.com/en/download/studio",
            Slicer::Orca => "https://github.com/OrcaSlicer/OrcaSlicer/releases/latest",
            Slicer::EasyPrint | Slicer::Custom => EASY_PRINT,
        }
    }

    /// Its programs, in a folder or on the PATH.
    fn programs(self) -> &'static [&'static str] {
        match self {
            Slicer::Bambu if cfg!(windows) => &["bambu-studio.exe", "BambuStudio.exe"],
            Slicer::Bambu => &["bambu-studio", "BambuStudio", "bambustudio"],
            Slicer::Orca if cfg!(windows) => &["orca-slicer.exe", "OrcaSlicer.exe"],
            Slicer::Orca => &["orca-slicer", "OrcaSlicer", "orcaslicer"],
            Slicer::EasyPrint | Slicer::Custom => &[],
        }
    }

    /// Its folders under Program Files, its Flatpaks, and how the names of
    /// its AppImages and of its macOS program begin.
    fn folders(self) -> &'static [&'static str] {
        match self {
            Slicer::Bambu => &["Bambu Studio", "BambuStudio"],
            Slicer::Orca => &["OrcaSlicer", "Orca Slicer"],
            Slicer::EasyPrint | Slicer::Custom => &[],
        }
    }

    fn flatpaks(self) -> &'static [&'static str] {
        match self {
            Slicer::Bambu => &["com.bambulab.BambuStudio"],
            Slicer::Orca => &["com.orcaslicer.OrcaSlicer", "io.github.orcaslicer.OrcaSlicer", "io.github.softfever.OrcaSlicer"],
            Slicer::EasyPrint | Slicer::Custom => &[],
        }
    }

    fn word(self) -> &'static str {
        match self {
            Slicer::Bambu => "bambu",
            Slicer::Orca => "orca",
            Slicer::EasyPrint | Slicer::Custom => "",
        }
    }
}

/// A slicer on this computer, and how it is started.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub path: PathBuf,
    /// The id of a Flatpak (then `path` is `flatpak`).
    pub flatpak: Option<&'static str>,
}

impl Program {
    fn shown(&self) -> String {
        self.flatpak.map_or_else(|| self.path.display().to_string(), |id| format!("Flatpak {id}"))
    }

    fn command(&self, file: &Path) -> Command {
        let mut c = Command::new(&self.path);
        if let Some(id) = self.flatpak {
            // It sees only what it is let see.
            c.arg("run").arg(format!("--filesystem={}", file.parent().unwrap_or(Path::new("/")).display())).arg(id);
        }
        c.arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c
    }
}

/// Programs the user pointed to, by the slicer's word.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Chosen {
    bambu: Option<PathBuf>,
    /// (The name it had when there was only this one.)
    #[serde(alias = "slicer")]
    orca: Option<PathBuf>,
    custom: Option<PathBuf>,
}

impl Chosen {
    fn file() -> Option<PathBuf> {
        Some(crate::recent::dir()?.join("printing.json"))
    }

    fn load() -> Chosen {
        Chosen::file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self) {
        let Some(f) = Chosen::file() else { return };
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(f, serde_json::to_string_pretty(self).unwrap_or_default());
    }

    fn of(&mut self, s: Slicer) -> Option<&mut Option<PathBuf>> {
        match s {
            Slicer::Bambu => Some(&mut self.bambu),
            Slicer::Orca => Some(&mut self.orca),
            Slicer::Custom => Some(&mut self.custom),
            Slicer::EasyPrint => None,
        }
    }
}

fn var(n: &str) -> Option<PathBuf> {
    std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The program where the user pointed: it, or the one in that folder.
fn program_at(s: Slicer, p: &Path) -> Option<PathBuf> {
    if p.is_dir() && p.extension().is_none_or(|e| e != "app") {
        return s.programs().iter().map(|n| p.join(n)).find(|p| p.is_file());
    }
    p.exists().then(|| p.to_path_buf())
}

/// The newest AppImage of it in `dirs`.
fn app_image(s: Slicer, dirs: &[PathBuf]) -> Option<PathBuf> {
    let named = |e: &std::fs::DirEntry| {
        let n = e.file_name().to_string_lossy().to_lowercase();
        n.contains(s.word()) && n.ends_with(".appimage")
    };
    dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).filter(named).max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok()).map(|e| e.path())
}

/// Looks where the user pointed, then where it is put by its installers.
/// Only by its files: asking each program would take seconds.
pub fn find(s: Slicer) -> Option<Program> {
    if platform::WEB || s == Slicer::EasyPrint {
        return None;
    }
    let plain = |path: PathBuf| Program { path, flatpak: None };
    if let Some(p) = Chosen::load().of(s).and_then(|p| p.as_deref().and_then(|p| program_at(s, p))) {
        return Some(plain(p));
    }
    if s == Slicer::Custom {
        return None;
    }
    let path: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let in_dirs = |dirs: &[PathBuf], names: &[&str]| dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file());
    if cfg!(windows) {
        let dirs: Vec<PathBuf> = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(|v| var(v)).flat_map(|d| s.folders().iter().flat_map(move |f| [d.join(f), d.join("Programs").join(f)])).chain(path).collect();
        return in_dirs(&dirs, s.programs()).map(plain);
    }
    let home = var("HOME");
    if cfg!(target_os = "macos") {
        let dirs = [Some(PathBuf::from("/Applications")), home.map(|h| h.join("Applications"))];
        return dirs.iter().flatten().flat_map(|d| s.folders().iter().map(move |f| d.join(format!("{f}.app/Contents/MacOS/{f}")))).find(|p| p.is_file()).map(plain);
    }
    if let Some(p) = in_dirs(&path, s.programs()) {
        return Some(plain(p));
    }
    let home = home?;
    let dirs: Vec<PathBuf> = ["Applications", "Downloads", "Apps", "AppImages", "bin", ".local/bin", "Desktop", "Programs"].iter().map(|d| home.join(d)).chain(["/opt".into()]).collect();
    if let Some(p) = app_image(s, &dirs) {
        return Some(plain(p));
    }
    let flatpak = in_dirs(&path, &["flatpak"])?;
    let apps = [PathBuf::from("/var/lib/flatpak/app"), home.join(".local/share/flatpak/app")];
    s.flatpaks().iter().find(|id| apps.iter().any(|a| a.join(id).is_dir())).map(|id| Program { path: flatpak, flatpak: Some(id) })
}

/// The window that asks which slicer.
pub struct Ask {
    pub sources: Vec<Source>,
    /// What is sent, for the title: "Bracket", "2 bodies of Keychain".
    what: String,
    found: [Option<Program>; 4],
    /// Chosen: it is written and sent once the kernel is at hand.
    pub go: Option<Slicer>,
    /// What went wrong.
    failed: Option<String>,
    /// Saved for EasyPrint, whose page is open now.
    pub saved: Option<PathBuf>,
}

/// Post Process ▸ 3D Printing: asks for the slicer once the model is built.
pub fn request(cad: &mut Cad, sources: Vec<Source>) {
    cad.print_req = Some(if sources.is_empty() { vec![Source::Part] } else { sources });
    cad.context_menu = None;
}

/// The sources for bodies of the model: the body itself in a part, its
/// component in an assembly.
pub fn sources_of(cad: &Cad, bodies: &[usize]) -> Vec<Source> {
    let mut v: Vec<Source> = vec![];
    for b in bodies {
        let s = match cad.out.labels.get(*b) {
            Some(l) if cad.in_assembly() => Source::Component(l.comp),
            _ => Source::Body(*b),
        };
        if !v.contains(&s) {
            v.push(s);
        }
    }
    v
}

/// A component that is not printed with the whole: hardware from the
/// Toolbox, or a part whose custom property "Purchased" says yes.
fn bought(cad: &Cad, comp: u32) -> bool {
    let Some(a) = cad.asm.as_ref() else { return false };
    let Some(slot) = a.a.comp(comp).and_then(|c| a.a.slot(c.part)) else { return false };
    slot.hardware.is_some() || is_purchased(&slot.props) || is_purchased(&slot.doc.props)
}

fn is_purchased(props: &[mendy_document::config::Prop]) -> bool {
    props.iter().any(|p| p.name.trim().eq_ignore_ascii_case("purchased") && matches!(p.value.trim().to_lowercase().as_str(), "yes" | "y" | "true" | "1" | "x"))
}

/// Which bodies of the model that is.
pub fn bodies_of(cad: &Cad, sources: &[Source]) -> Vec<usize> {
    let solid = (0..cad.out.bodies.len()).filter(|i| !cad.out.bodies[*i].surface);
    let comp = |i: usize| cad.out.labels.get(i).filter(|_| cad.in_assembly()).map(|l| l.comp);
    let all: Vec<usize> = solid.collect();
    let picked = |whole: bool| -> Vec<usize> {
        all.iter().copied().filter(|&i| match comp(i) {
            _ if whole => true,
            Some(c) => sources.contains(&Source::Component(c)) || sources.contains(&Source::Part) && !bought(cad, c),
            None => sources.contains(&Source::Part) || sources.contains(&Source::Body(i)),
        }).collect()
    };
    match picked(false) {
        // An assembly of bought parts alone.
        v if v.is_empty() && sources.contains(&Source::Part) => picked(true),
        v => v,
    }
}

/// The bodies as they are in the model to each other, on the bed: what is up
/// in the model is up on the printer, its front to the front, its middle at
/// the origin and its lowest point on the bed.
pub fn on_bed(mut bodies: Vec<MeshBody>) -> Vec<MeshBody> {
    let up = |p: &DVec3| DVec3::new(p.x, -p.z, p.y);
    let (lo, hi) = bodies.iter().flat_map(|b| &b.points).map(up).fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(l, h), p| (l.min(p), h.max(p)));
    let by = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z);
    bodies.iter_mut().flat_map(|b| &mut b.points).for_each(|p| *p = up(p) - by);
    bodies
}

fn name_of(cad: &Cad) -> String {
    let n = match &cad.asm {
        Some(a) if cad.in_assembly() => &a.a.name,
        _ => &cad.doc.name,
    };
    if n.trim().is_empty() { "Part".into() } else { n.trim().to_string() }
}

/// The 3MF of what is sent: one object, each body a part of it.
pub fn three_mf(cad: &Cad, kernel: &mendy_kernel::Kernel, sources: &[Source]) -> Result<(String, Vec<u8>), String> {
    let ids = bodies_of(cad, sources);
    let mut all: Vec<Option<MeshBody>> = kernel.mesh_bodies(&|i| cad.body_name(i))?.into_iter().map(Some).collect();
    let bodies: Vec<MeshBody> = ids.iter().filter_map(|i| all.get_mut(*i)?.take()).filter(|b| !b.triangles.is_empty()).collect();
    if bodies.is_empty() {
        return Err("There is no solid body to print.".into());
    }
    let name = match (&bodies[..], sources) {
        (_, [Source::Part]) => name_of(cad),
        ([b], _) => b.name.clone(),
        _ => name_of(cad),
    };
    Ok((name.clone(), mendy_document::export::three_mf_whole(&name, &on_bed(bodies))))
}

/// A name a file may have anywhere.
fn file_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let n = n.trim().trim_matches('.').chars().take(80).collect::<String>();
    if n.trim().is_empty() { "Part".into() } else { n.trim().to_string() }
}

/// The user's folder of downloads: where an upload is looked for first.
fn downloads() -> PathBuf {
    let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    // (Named in another language on some Linux desktops.)
    let named = home.as_ref().filter(|_| cfg!(target_os = "linux")).and_then(|h| {
        let t = std::fs::read_to_string(var("XDG_CONFIG_HOME").unwrap_or_else(|| h.join(".config")).join("user-dirs.dirs")).ok()?;
        let v = t.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?.trim_matches('"').to_string();
        Some(v.strip_prefix("$HOME/").map_or_else(|| PathBuf::from(&v), |r| h.join(r)))
    });
    named.or_else(|| home.map(|h| h.join("Downloads"))).filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir)
}

/// `name.3mf` in the folder, numbered if there is one already.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    std::iter::once(dir.join(format!("{name}.3mf"))).chain((2..).map(|i| dir.join(format!("{name} ({i}).3mf")))).find(|p| !p.exists()).unwrap_or_else(|| dir.join(format!("{name}.3mf")))
}

/// Starts it with the file. It goes on when Mendy CAD is closed.
fn start(p: &Program, file: &Path) -> Result<(), String> {
    let mut child = p.command(file).spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("{} is not allowed to run. Make it executable in its properties, then try again.", p.path.display()),
        _ => format!("{} did not start: {e}", p.path.display()),
    })?;
    let _ = std::thread::Builder::new().name("slicer".into()).spawn(move || child.wait());
    Ok(())
}

/// Writes the file and hands it over.
fn send(cad: &Cad, kernel: &mendy_kernel::Kernel, sources: &[Source], to: Slicer, found: Option<&Program>) -> Result<PathBuf, String> {
    let (name, bytes) = three_mf(cad, kernel, sources)?;
    let name = file_name(&name);
    let write = |p: &Path| platform::write_atomic(p, &bytes).map_err(|e| format!("{} could not be written: {e}", p.display()));
    if to == Slicer::EasyPrint {
        let p = free_name(&downloads(), &name);
        write(&p)?;
        return Ok(p);
    }
    let program = found.ok_or_else(|| format!("{} was not found on this computer.", to.name()))?;
    // (A folder of its own for each, as another may still be reading the last.)
    let dir = std::env::temp_dir().join(format!("mendy-cad-slicer-{}-{}", std::process::id(), (platform::unix_secs() * 1000.0) as u64));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join(format!("{name}.3mf"));
    write(&p)?;
    start(program, &p)?;
    Ok(p)
}

/// Opens the window for what was asked, and sends what was chosen in it.
pub fn system(mut cad: ResMut<Cad>, kernel: NonSend<KernelRes>) {
    let c = cad.bypass_change_detection();
    if c.print_req.is_none() && c.slicer.as_ref().is_none_or(|s| s.go.is_none()) || c.lent || c.needs_rebuild {
        return;
    }
    if let Some(sources) = cad.print_req.take() {
        open(&mut cad, sources);
    }
    let Some((to, sources, found)) = cad.slicer.as_mut().and_then(|s| s.go.take().map(|to| (to, s.sources.clone(), s.found[to as usize].clone()))) else { return };
    match send(&cad, &kernel.0, &sources, to, found.as_ref()) {
        Ok(p) if to == Slicer::EasyPrint => {
            cad.set_status(format!("Saved {}", p.display()));
            if let Some(s) = cad.slicer.as_mut() {
                (s.saved, s.failed) = (Some(p), None);
            }
        }
        Ok(_) => {
            cad.slicer = None;
            let name = match (to, &found) {
                (Slicer::Custom, Some(p)) => p.path.file_stem().map_or("your slicer".into(), |n| n.to_string_lossy().into_owned()),
                _ => to.name().to_string(),
            };
            cad.set_status(format!("Opening in {name}..."));
        }
        Err(e) => {
            if let Some(s) = cad.slicer.as_mut() {
                s.failed = Some(e);
            }
        }
    }
}

pub fn open(cad: &mut Cad, sources: Vec<Source>) {
    if cad.home || cad.in_drawing || cad.sketch.is_some() {
        return cad.set_status("Open a part or an assembly, and finish its sketch, first.");
    }
    let n = bodies_of(cad, &sources).len();
    if n == 0 {
        return cad.set_status("There is no solid body to print.");
    }
    let name = name_of(cad);
    let what = match (&sources[..], cad.in_assembly()) {
        ([Source::Part], _) => name,
        ([Source::Body(b)], _) => cad.body_name(*b),
        (s, true) => format!("{} of {name}", if s.len() == 1 { "1 component".to_string() } else { format!("{} components", s.len()) }),
        (s, false) => format!("{} bodies of {name}", s.len()),
    };
    cad.slicer = Some(Box::new(Ask { sources, what, found: Slicer::ALL.map(find), go: None, failed: None, saved: None }));
}

/// A row to choose a slicer: its mark, its name and a line under it. The
/// whole of it is a button when it can be used.
fn row(ui: &mut egui::Ui, s: Slicer, under: &str, on: bool, right: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - right, 46.0), if on { egui::Sense::click() } else { egui::Sense::hover() });
    let p = ui.painter();
    let lit = on && resp.hovered();
    p.rect(r, 4.0, if lit { Color32::from_rgb(229, 241, 251) } else { Color32::WHITE }, Stroke::new(1.0, if lit { Color32::from_rgb(120, 170, 220) } else { Color32::from_rgb(212, 215, 221) }), egui::StrokeKind::Inside);
    let mark = egui::Rect::from_center_size(pos2(r.left() + 25.0, r.center().y), vec2(28.0, 28.0));
    p.rect_filled(mark, 6.0, if on { s.color() } else { Color32::from_gray(170) });
    p.text(mark.center(), Align2::CENTER_CENTER, &s.name()[..1], FontId::proportional(16.0), Color32::WHITE);
    let ink = if on { Color32::from_rgb(25, 28, 34) } else { Color32::from_gray(120) };
    p.text(pos2(r.left() + 50.0, r.center().y - 8.0), Align2::LEFT_CENTER, s.name(), FontId::proportional(14.0), ink);
    let mut job = egui::text::LayoutJob::simple_singleline(under.into(), FontId::proportional(11.0), Color32::from_gray(120));
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 60.0);
    let g = p.layout_job(job);
    p.galley(pos2(r.left() + 50.0, r.center().y + 2.0), g, Color32::BLACK);
    if on { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Where a slicer that was not found is, or where to get it. True when
/// the user pointed to it.
fn missing(ui: &mut egui::Ui, s: Slicer) -> bool {
    let mut found = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        if ui.add_sized(vec2(78.0, 22.0), egui::Button::new("Browse...")).on_hover_text(format!("Show where {} is on this computer.", s.name())).clicked() {
            found = browse(s);
        }
        if ui.add_sized(vec2(78.0, 22.0), egui::Button::new("Download")).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(s.page()));
        }
    });
    found
}

/// Asks for its program, and keeps it.
fn browse(s: Slicer) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut d = rfd::FileDialog::new().set_title(if s == Slicer::Custom { "Choose the program of your slicer".to_string() } else { format!("Where is {}?", s.name()) });
        if cfg!(windows) {
            d = d.add_filter("Programs", &["exe"]);
        }
        let Some(p) = d.pick_file() else { return false };
        let mut c = Chosen::load();
        if let Some(x) = c.of(s) {
            *x = Some(p);
        }
        c.save();
        true
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = s;
        false
    }
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut w) = cad.slicer.take() else { return };
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    // (An id for each, or the second would be as tall as the first.)
    crate::prompt::modal(ctx, if w.saved.is_some() { "slicer_saved" } else { "slicer" }, "3D Printing", 440.0, |ui| {
        if let Some(p) = &w.saved {
            ui.label(RichText::new("Upload it in EasyPrint").size(14.5).strong());
            ui.add(egui::Label::new(format!("EasyPrint is open in your browser. There, sign in, then click Models > Add... > Upload model, and choose:")).wrap());
            ui.add(egui::Label::new(RichText::new(p.display().to_string()).monospace().size(11.5)).wrap());
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close |= crate::prompt::button(ui, "Close", true);
                if crate::prompt::button(ui, "Show in Folder", false) {
                    platform::show_folder(p.parent().unwrap_or(Path::new(".")));
                }
                if crate::prompt::button(ui, "Open EasyPrint", false) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(EASY_PRINT));
                }
            });
            return;
        }
        ui.add(egui::Label::new(RichText::new(format!("Open {} in:", w.what)).size(14.5).strong()).truncate());
        ui.add_space(4.0);
        for s in Slicer::ALL {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (easy, custom) = (s == Slicer::EasyPrint, s == Slicer::Custom);
                let found = w.found[s as usize].as_ref();
                let (known, full) = (found.is_some(), found.map(Program::shown).unwrap_or_default());
                // (The name of the file alone; all of it when pointed at.)
                let found = found.map(|p| if p.flatpak.is_some() { p.shown() } else { p.path.file_name().map_or(full.clone(), |n| n.to_string_lossy().into_owned()) });
                let on = easy || custom || known;
                let under = match (s, found) {
                    (Slicer::EasyPrint, _) => "In the browser, with a Prusa account".to_string(),
                    (_, Some(p)) => p,
                    (Slicer::Custom, None) => "Choose the program of another slicer...".into(),
                    (_, None) => "Not found on this computer".into(),
                };
                let mut r = row(ui, s, &under, on, if on && !(custom && known) { 0.0 } else { 84.0 });
                if known {
                    r = r.on_hover_text(full);
                }
                if r.clicked() {
                    // (Another slicer is asked for once, then it is kept.)
                    if custom && !known && browse(s) {
                        w.found[s as usize] = find(s);
                    }
                    if easy || w.found[s as usize].is_some() {
                        (w.go, w.failed) = (Some(s), None);
                    }
                    if easy {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(EASY_PRINT));
                    }
                }
                let again = if custom && known { ui.add_sized(vec2(78.0, 22.0), egui::Button::new("Change...")).clicked() && browse(s) } else { !on && missing(ui, s) };
                if again {
                    w.found[s as usize] = find(s);
                }
            });
        }
        if let Some(e) = &w.failed {
            ui.add(egui::Label::new(RichText::new(e).color(Color32::from_rgb(200, 0, 0))).wrap());
        }
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| close |= crate::prompt::button(ui, "Cancel", false));
    });
    if !close {
        cad.slicer = Some(w);
    }
}

/// Options ▸ 3D Printing: where the slicers are.
pub fn options_page(ui: &mut egui::Ui) {
    ui.label("Post Process > 3D Printing opens the model in one of these.");
    if platform::WEB {
        ui.label("In the browser, use File > Export > 3MF and open that in your slicer.");
        return;
    }
    let mut c = Chosen::load();
    for s in [Slicer::Bambu, Slicer::Orca, Slicer::Custom] {
        ui.add_space(6.0);
        ui.label(RichText::new(s.name()).strong());
        let at = find(s).map_or_else(|| if s == Slicer::Custom { "The program of another slicer, none chosen yet".to_string() } else { "Not found".to_string() }, |p| p.shown());
        ui.add(egui::Label::new(RichText::new(at).weak().size(11.5)).wrap());
        ui.horizontal(|ui| {
            if ui.button("Browse...").clicked() {
                browse(s);
            }
            let own = c.of(s).is_some_and(|p| p.is_some());
            if own && ui.button(if s == Slicer::Custom { "Clear" } else { "Find by itself" }).clicked() {
                if let Some(p) = c.of(s) {
                    *p = None;
                }
                c.save();
            }
            if s != Slicer::Custom && ui.button("Download").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(s.page()));
            }
        });
    }
    ui.add_space(6.0);
    ui.label(RichText::new("Prusa EasyPrint").strong());
    ui.label(RichText::new("A page of the browser: the model is saved to your downloads, to be uploaded there.").weak().size(11.5));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_get_names_that_work_and_are_free() {
        assert_eq!(file_name(" A/B: \"C\" "), "A_B_ _C_");
        assert_eq!(file_name("..."), "Part");
        let d = std::env::temp_dir().join(format!("mendy-free-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free_name(&d, "P"), d.join("P.3mf"));
        std::fs::write(d.join("P.3mf"), "").unwrap();
        assert_eq!(free_name(&d, "P"), d.join("P (2).3mf"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn slicers_are_found_by_their_files() {
        let d = std::env::temp_dir().join(format!("mendy-find-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["Bambu_Studio_ubuntu-24.04_PR-8583.AppImage", "OrcaSlicer_Linux_V2.3.AppImage", "OrcaSlicer.zip"] {
            std::fs::write(d.join(n), "").unwrap();
        }
        assert_eq!(app_image(Slicer::Bambu, &[d.clone()]), Some(d.join("Bambu_Studio_ubuntu-24.04_PR-8583.AppImage")));
        assert_eq!(app_image(Slicer::Orca, &[d.clone()]), Some(d.join("OrcaSlicer_Linux_V2.3.AppImage")));
        let name = Slicer::Orca.programs()[0];
        assert_eq!(program_at(Slicer::Orca, &d), None);
        std::fs::write(d.join(name), "").unwrap();
        assert_eq!(program_at(Slicer::Orca, &d), Some(d.join(name)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_program_chosen_before_is_kept() {
        assert_eq!(find(Slicer::Custom), None, "none is guessed");
        let c: Chosen = serde_json::from_str(r#"{"slicer":"/a/Orca.AppImage","printer":"X","filament":"Y","process":"Z"}"#).unwrap();
        assert_eq!((c.orca, c.bambu), (Some("/a/Orca.AppImage".into()), None));
    }
}
