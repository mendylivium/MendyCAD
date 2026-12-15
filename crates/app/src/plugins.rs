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
//!
//! A command with `inputs` first asks for them in a dialog and sends them as
//! `"inputs": {id: value}`. An answer with `"part": {"name", "steps": [{"tool",
//! "args"}]}` makes a new part from Mendy's modelling commands (as the AI
//! uses them), on a thread with a kernel of its own, then opens it in a tab.
//! A command with `"preview": true` is asked again while its dialog is open,
//! with `"preview": true` in the request, and its part is drawn from above.
//!
//! A command with `"edits": true` may change the open part: it is sent the
//! part as get_state gives it (`"model"`) and what is selected, and may
//! answer `"edit": {"steps": [...]}`, made as one step to undo (`edit`).
//! An input of kind "selection" asks for faces, edges, bodies, features or
//! planes picked in the window. Commands are tools of the AI too (`tools`),
//! buttons in the CommandManager (`"ribbon"`), and a plugin may bring color
//! themes (`themes`), file formats for Open and Export (`formats`) and
//! panels docked at the side (`panels`). What it asks for is shown before
//! it is installed or first runs, and kept (`grants`).

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy_egui::egui;
use serde::Deserialize;

use crate::commands::{Format, KernelRes};

pub mod edit;
pub mod formats;
pub mod grants;
pub mod panels;
mod preview;
pub mod themes;
pub mod tools;

/// What plugins use of the AI's tools. The browser has none of them, and no
/// plugin runs there either, so there the same names do nothing.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use crate::mcp;
#[cfg(target_arch = "wasm32")]
pub(crate) mod mcp {
    use crate::state::{Cad, Sel};
    use bevy::math::DVec3;
    use serde_json::{json, Value};

    const NONE: &str = "Plugins do not run in the browser.";

    pub fn perform(_: &mut Cad, _: &mut mendy_kernel::Kernel, _: &str, _: &Value) -> Value {
        json!({"isError": true, "content": [{"type": "text", "text": NONE}]})
    }
    pub fn describe(_: &Cad, _: &Sel) -> (String, Value) {
        (String::new(), json!({}))
    }
    pub fn model_state(_: &Cad) -> Value {
        json!({})
    }
    pub fn pick_face(_: &Cad, _: &Value) -> Result<usize, String> {
        Err(NONE.into())
    }
    pub fn pick_edge(_: &Cad, _: &Value) -> Result<usize, String> {
        Err(NONE.into())
    }
    pub fn face_distances(_: &Cad, _: DVec3) -> Vec<f64> {
        Vec::new()
    }
    pub fn point_on_face(_: &Cad, _: usize) -> Option<DVec3> {
        None
    }
}
use crate::state::Cad;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub about: String,
    /// The program and its arguments; a relative program is first looked
    /// for in the plugin's folder.
    pub run: Vec<String>,
    /// A picture (PNG in its folder) for its menu items and dialogs.
    #[serde(default)]
    pub icon: String,
    /// Who made it, and where it is from.
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub commands: Vec<PluginCommand>,
    /// Theme files (JSON in its folder), listed in Options ▸ General.
    #[serde(default)]
    pub themes: Vec<String>,
    /// File kinds it opens or exports.
    #[serde(default)]
    pub formats: Vec<formats::FileFormat>,
    /// Panels docked at the side, drawn from what it answers.
    #[serde(default)]
    pub panels: Vec<panels::PanelDef>,
    /// What it says it does besides, shown before it is allowed.
    #[serde(default)]
    pub permissions: Declared,
}

/// What a plugin says of itself, beyond what it asks Mendy for.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Declared {
    #[serde(default)]
    pub network: bool,
    /// Folders it reads or writes.
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub about: String,
}

fn yes() -> bool {
    true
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
    /// Asked for in a dialog before the program runs.
    #[serde(default)]
    pub inputs: Vec<Input>,
    /// A picture of its own (PNG in the plugin's folder, or a name of one of
    /// Mendy's icons); else the plugin's.
    #[serde(default)]
    pub icon: String,
    /// Its dialog shows the part from above, as the program answers with
    /// `"preview": true` in the request (a part's sketches, extruded).
    #[serde(default)]
    pub preview: bool,
    /// What several of its parts are called, like "Keychains": its dialog
    /// then keeps a list of them (Create Another) and asks for them all in
    /// one request, `"batch": [inputs, ...]`, to be made as one part.
    #[serde(default)]
    pub batch: String,
    /// It may change the open part: it is sent the model and may answer
    /// `"edit": {"steps": [...]}`.
    #[serde(default)]
    pub edits: bool,
    /// The CommandManager tab of its button: "Plugins" (the default), one
    /// of Mendy's ("Features", "Sketch", "Surfaces", "Sheet Metal",
    /// "Weldments", "Evaluate", "Render Tools"), or "none".
    #[serde(default)]
    pub ribbon: String,
    /// The AI assistant may run it (when the user allowed the plugin so).
    #[serde(default = "yes")]
    pub ai: bool,
}

/// A value a command asks for, or a heading over the ones after it.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Input {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// "number" (the default), "integer", "choice", "bool", "text", "file",
    /// "color" (#rrggbb), "selection" (things picked in the window, of the
    /// kinds in `filters`: face, edge, body, feature, sketch, plane; `min`
    /// and `max` count them), or "group": a heading that can be folded,
    /// over the inputs up to the next one.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub default: serde_json::Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Step of a number's arrows and dragging.
    pub step: Option<f64>,
    /// Shown after a number, like "mm" or "°".
    #[serde(default)]
    pub unit: String,
    /// The choices of a "choice".
    #[serde(default)]
    pub options: Vec<String>,
    /// "tiles": a choice shown as pictures (option_icons) to click.
    #[serde(default)]
    pub style: String,
    /// A picture for each choice: PNG in the plugin's folder.
    #[serde(default)]
    pub option_icons: std::collections::BTreeMap<String, String>,
    /// A group's (or a field's) icon: PNG in the plugin's folder, or one of
    /// Mendy's own by name (text, circle, ring, border, color, font, gear...).
    #[serde(default)]
    pub icon: String,
    /// A group starts folded.
    #[serde(default)]
    pub closed: bool,
    /// A text of several lines.
    #[serde(default)]
    pub multiline: bool,
    /// A "font"'s own fonts (files in the plugin's folder) by name, listed
    /// before the installed ones. A font chosen that is not one of these is
    /// sent with its file as `<id>_file`.
    #[serde(default)]
    pub option_files: std::collections::BTreeMap<String, String>,
    /// A file's kinds, like ["ttf", "otf"]; a selection's.
    #[serde(default)]
    pub filters: Vec<String>,
    #[serde(default)]
    pub about: String,
    /// Shown only while each named input has one of these values ("true"
    /// or "false" for a bool).
    #[serde(default)]
    pub show: std::collections::BTreeMap<String, Vec<serde_json::Value>>,
}

impl Input {
    fn first(&self) -> serde_json::Value {
        match self.kind.as_str() {
            "choice" => self.default.as_str().filter(|d| self.options.iter().any(|o| o == d)).or(self.options.first().map(String::as_str)).unwrap_or_default().into(),
            "font" => self.default.as_str().or(self.options.first().map(String::as_str)).unwrap_or(mendy_document::text::DEFAULT_FONT).into(),
            "bool" => self.default.as_bool().unwrap_or(false).into(),
            "integer" => (self.default.as_f64().unwrap_or(self.min.unwrap_or(0.0)).round() as i64).into(),
            "text" | "file" => self.default.as_str().unwrap_or_default().into(),
            "color" => self.default.as_str().filter(|c| color_of(c).is_some()).unwrap_or("#808080").into(),
            "group" => serde_json::Value::Null,
            "selection" => serde_json::Value::Array(vec![]),
            _ => self.default.as_f64().unwrap_or(self.min.unwrap_or(0.0)).into(),
        }
    }

    fn group(&self) -> bool {
        self.kind == "group"
    }

    /// Whether it is asked for, with these values.
    pub fn shown(&self, values: &serde_json::Map<String, serde_json::Value>) -> bool {
        self.show.iter().all(|(k, allowed)| {
            let v = match values.get(k) {
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Bool(b)) => b.to_string(),
                _ => return false,
            };
            allowed.iter().any(|a| match a {
                serde_json::Value::String(a) => *a == v,
                serde_json::Value::Bool(a) => a.to_string() == v,
                _ => false,
            })
        })
    }
}

/// #rrggbb as a colour.
fn color_of(s: &str) -> Option<egui::Color32> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(h, 16).ok()?;
    Some(egui::Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

/// One of Mendy's icons, by a name a plugin may give.
fn builtin_icon(name: &str) -> Option<crate::icons::Icon> {
    use crate::icons::Icon;
    Some(match name.to_lowercase().as_str() {
        "text" | "font" | "letters" => Icon::Text,
        "circle" | "ring" | "keyring" | "hole" => Icon::Circle,
        "border" | "offset" | "outline" => Icon::Offset,
        "color" | "colors" | "appearance" => Icon::Appearance,
        "gear" | "options" | "settings" => Icon::Options,
        "size" | "measure" | "dimensions" => Icon::SmartDim,
        "helix" => Icon::Helix,
        "thread" | "worm" => Icon::Thread,
        "extrude" | "height" => Icon::Extrude,
        "sketch" => Icon::Sketch,
        "part" => Icon::Part,
        "rect" | "plate" | "base" => Icon::Rect,
        "pattern" | "teeth" => Icon::CircularPattern,
        "angle" | "rotate" => Icon::Rotate,
        "print" | "printer" => Icon::Printer,
        "filament" => Icon::Filament,
        "fillet" | "round" => Icon::Fillet,
        "chamfer" => Icon::Chamfer,
        "table" | "list" | "report" => Icon::Table,
        "mass" | "info" => Icon::MassProps,
        "open" | "import" => Icon::Open,
        "save" | "export" => Icon::Save,
        "theme" | "paint" => Icon::Appearance,
        _ => return None,
    })
}

/// A plugin's picture or one of Mendy's icons, drawn in `rect`.
fn draw_icon(ui: &egui::Ui, dir: &Path, name: &str, rect: egui::Rect) -> bool {
    if name.is_empty() {
        return false;
    }
    if let Some(i) = builtin_icon(name) {
        crate::icons::paint(ui.painter(), rect, i, true);
        return true;
    }
    match picture(ui.ctx(), dir, name) {
        Some(t) => {
            egui::Image::new(&t).paint_at(ui, rect);
            true
        }
        None => false,
    }
}

/// A PNG of a plugin, made a texture once.
fn picture(ctx: &egui::Context, dir: &Path, name: &str) -> Option<egui::TextureHandle> {
    let path = dir.join(name);
    let key = path.to_string_lossy().to_string();
    let id = egui::Id::new(("plugin_picture", &key));
    if let Some(t) = ctx.data_mut(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    let t = std::fs::read(&path).ok().and_then(|b| crate::home::picture(ctx, &key, &b));
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

impl PluginCommand {
    pub fn post_process(&self) -> bool {
        self.menu.eq_ignore_ascii_case("post process")
    }

    fn format(&self) -> Result<Option<Format>, String> {
        parse_format(&self.format)
    }
}

/// The format the model is written in for a plugin: none, or one of these.
pub(crate) fn parse_format(f: &str) -> Result<Option<Format>, String> {
    Ok(Some(match f.to_lowercase().as_str() {
        "" | "none" => return Ok(None),
        "3mf" => Format::ThreeMf,
        "stl" => Format::Stl,
        "step" | "stp" => Format::Step,
        "obj" => Format::Obj,
        "ifc" => Format::Ifc,
        f => return Err(format!("the format \"{f}\" is not known (3mf, stl, step, obj or ifc)")),
    }))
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

pub(crate) struct Found {
    read: bool,
    plugins: Vec<Plugin>,
    broken: Vec<Broken>,
    pub themes: Vec<themes::Theme>,
}

/// For every thread: the AI's tools are listed on others.
static FOUND: Mutex<Found> = Mutex::new(Found { read: false, plugins: Vec::new(), broken: Vec::new(), themes: Vec::new() });

thread_local! {
    static ASKED: RefCell<Option<(usize, usize, Option<serde_json::Map<String, serde_json::Value>>)>> = const { RefCell::new(None) };
    static DIALOG: RefCell<Option<Dialog>> = const { RefCell::new(None) };
    /// The values last given to each command, by plugin and command.
    static GIVEN: RefCell<std::collections::HashMap<(String, String), serde_json::Map<String, serde_json::Value>>> = RefCell::default();
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
    /// The inputs of each part asked for together (Generate), for the run.
    static BATCH: RefCell<Vec<serde_json::Map<String, serde_json::Value>>> = const { RefCell::new(Vec::new()) };
}

/// Where plugins are put.
pub fn folder() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("plugins"))
}

/// The folders read: the user's, those that came with Mendy (next to the
/// program) and those named by MENDY_PLUGINS.
fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = folder().into_iter().collect();
    if let Some(bin) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        v.push(bin.join("plugins"));
        // Linux, installed in ~/.local/bin by install.sh.
        v.push(bin.join("../lib/mendy-cad/plugins"));
    }
    // `cargo run`: the plugins in the source (their programs are beside Mendy).
    if cfg!(debug_assertions) {
        v.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins"));
    }
    if let Some(more) = std::env::var_os("MENDY_PLUGINS") {
        v.extend(std::env::split_paths(&more));
    }
    let mut seen = vec![];
    v.retain(|d| {
        let key = d.canonicalize().unwrap_or_else(|_| d.clone());
        let new = !seen.contains(&key);
        seen.push(key);
        new
    });
    v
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
            Ok(m) => match m.commands.iter().find_map(|c| c.format().err()).or_else(|| formats::check(&m)).or_else(|| panels::check(&m)) {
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

pub(crate) fn with_found<R>(f: impl FnOnce(&Found) -> R) -> R {
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if !found.read {
        found.read = true;
        (found.plugins, found.broken, found.themes) = (vec![], vec![], vec![]);
        if !cfg!(test) {
            for dir in folders() {
                let (p, b) = read_folder(&dir);
                // One of the user's comes before one of the same name that came with Mendy.
                for p in p {
                    if !found.plugins.iter().any(|q| q.manifest.name == p.manifest.name) {
                        found.plugins.push(p);
                    }
                }
                found.broken.extend(b);
            }
        }
        found.plugins.sort_by_key(|p| p.manifest.name.to_lowercase());
        let mut themes = vec![];
        let mut bad = vec![];
        for p in &found.plugins {
            let (t, b) = themes::read(&p.dir, &grants::key(p), &p.manifest.name, &p.manifest.themes);
            themes.extend(t);
            bad.extend(b.into_iter().map(|why| Broken { dir: p.dir.clone(), why }));
        }
        found.themes = themes;
        found.broken.extend(bad);
    }
    f(&found)
}

pub fn plugins() -> Vec<Plugin> {
    with_found(|f| f.plugins.clone())
}

/// Reads the folder again.
pub fn reload() {
    FOUND.lock().unwrap_or_else(|e| e.into_inner()).read = false;
}

/// The menu rows of the plugins' commands for one menu; true when one was chosen.
/// Under Tools, the panels too.
pub fn menu_items(ui: &mut egui::Ui, post_process: bool) -> bool {
    let chosen = items(ui, |c| c.post_process() == post_process);
    if !post_process && panels::any() {
        ui.separator();
        panels::menu_items(ui);
    }
    chosen
}

/// On the start page, with no part open: the commands that make a part of
/// their own and are sent none.
pub fn home_menu_items(ui: &mut egui::Ui) -> bool {
    items(ui, standalone)
}

/// Whether some command can run with no part open.
pub fn has_home_items() -> bool {
    with_found(|f| f.plugins.iter().any(|p| p.manifest.commands.iter().any(standalone)))
}

fn standalone(c: &PluginCommand) -> bool {
    !c.post_process() && c.format().is_ok_and(|f| f.is_none())
}

fn items(ui: &mut egui::Ui, wanted: impl Fn(&PluginCommand) -> bool) -> bool {
    let mut chosen = false;
    for (p, plugin) in plugins().iter().enumerate() {
        for (c, cmd) in plugin.manifest.commands.iter().enumerate() {
            if !wanted(cmd) {
                continue;
            }
            let tip = if cmd.about.is_empty() { format!("Plugin: {}", plugin.manifest.name) } else { format!("{}\nPlugin: {}", cmd.about, plugin.manifest.name) };
            let icon = if cmd.icon.is_empty() { plugin.manifest.icon.clone() } else { cmd.icon.clone() };
            let builtin = builtin_icon(&icon);
            let texture = if builtin.is_none() && !icon.is_empty() { picture(ui.ctx(), &plugin.dir, &icon) } else { None };
            let on = !busy();
            let row = crate::icons::menu_row_with(ui, on, &cmd.title, |p, r| {
                if let Some(i) = builtin {
                    crate::icons::paint(p, r, i, on);
                } else if let Some(t) = &texture {
                    p.image(t.id(), r.expand(1.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), if on { egui::Color32::WHITE } else { egui::Color32::from_white_alpha(110) });
                } else {
                    crate::icons::paint(p, r, crate::icons::Icon::Options, on);
                }
            });
            if row.on_hover_text(tip).clicked() {
                ASKED.with(|a| *a.borrow_mut() = Some((p, c, None)));
                chosen = true;
                ui.close();
            }
        }
    }
    chosen
}

/// Whether some plugin has a command for this menu.
pub fn has_items(post_process: bool) -> bool {
    with_found(|f| f.plugins.iter().any(|p| p.manifest.commands.iter().any(|c| c.post_process() == post_process) || !post_process && !p.manifest.panels.is_empty()))
}

// ---- CommandManager ----

/// The tab of Mendy's CommandManager a command's button is in ("Plugins"
/// for its own), or none.
fn ribbon_tab(c: &PluginCommand) -> Option<&str> {
    match c.ribbon.trim() {
        "" => Some("Plugins"),
        t if t.eq_ignore_ascii_case("none") => None,
        t => Some(t),
    }
}

/// Whether the Plugins tab has buttons.
pub fn has_ribbon() -> bool {
    with_found(|f| f.plugins.iter().any(|p| !p.manifest.panels.is_empty() || p.manifest.commands.iter().any(|c| ribbon_tab(c).is_some_and(|t| t.eq_ignore_ascii_case("Plugins")))))
}

/// The plugins' buttons in a tab of the CommandManager: in "Plugins" a
/// group for each plugin, with its panels; in one of Mendy's tabs, the
/// commands put there, after its own.
pub fn ribbon(ui: &mut egui::Ui, tab: &str, size: f32) {
    let own = tab == "Plugins";
    let mut first = true;
    for (p, plugin) in plugins().iter().enumerate() {
        let cmds: Vec<(usize, &PluginCommand)> = plugin.manifest.commands.iter().enumerate().filter(|(_, c)| ribbon_tab(c).is_some_and(|t| t.eq_ignore_ascii_case(tab))).collect();
        let panels: &[panels::PanelDef] = if own { &plugin.manifest.panels } else { &[] };
        if cmds.is_empty() && panels.is_empty() {
            continue;
        }
        if !first || !own {
            ui.separator();
        }
        first = false;
        for (c, cmd) in cmds {
            let icon = if cmd.icon.is_empty() { plugin.manifest.icon.clone() } else { cmd.icon.clone() };
            let tip = if cmd.about.is_empty() { format!("Plugin: {}", plugin.manifest.name) } else { format!("{}\nPlugin: {}", cmd.about, plugin.manifest.name) };
            if ribbon_button(ui, plugin, &icon, &cmd.title, size, false, !busy(), &tip).clicked() {
                ASKED.with(|a| *a.borrow_mut() = Some((p, c, None)));
            }
        }
        for d in panels {
            let icon = if d.icon.is_empty() { plugin.manifest.icon.clone() } else { d.icon.clone() };
            let on = panels::is_open(&plugin.manifest.name, &d.id);
            let tip = if d.about.is_empty() { format!("Shows or hides the panel. Plugin: {}", plugin.manifest.name) } else { format!("{}\nPlugin: {}", d.about, plugin.manifest.name) };
            if ribbon_button(ui, plugin, &icon, &d.title, size, on, true, &tip).clicked() {
                panels::toggle(&plugin.manifest.name, &d.id);
            }
        }
    }
}

/// A title on two lines when it is long, as Mendy's own buttons are.
fn two_lines(t: &str) -> String {
    if t.chars().count() <= 11 || t.contains('\n') {
        return t.to_string();
    }
    let mid = t.len() / 2;
    let at = t.char_indices().filter(|(_, c)| *c == ' ').map(|(i, _)| i).min_by_key(|i| i.abs_diff(mid));
    match at {
        Some(i) => format!("{}\n{}", &t[..i], &t[i + 1..]),
        None => t.to_string(),
    }
}

fn ribbon_button(ui: &mut egui::Ui, plugin: &Plugin, icon: &str, title: &str, size: f32, on: bool, enabled: bool, tip: &str) -> egui::Response {
    let builtin = builtin_icon(icon);
    let texture = if builtin.is_none() && !icon.is_empty() { picture(ui.ctx(), &plugin.dir, icon) } else { None };
    let label = two_lines(title);
    crate::icons::picture_button(ui, builtin.unwrap_or(crate::icons::Icon::Options), size, Some(&label), on, enabled, tip, |p, r| {
        if let Some(i) = builtin {
            crate::icons::paint(p, r, i, enabled);
        } else if let Some(t) = &texture {
            p.image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), if enabled { egui::Color32::WHITE } else { egui::Color32::from_white_alpha(110) });
        } else {
            crate::icons::paint(p, r, crate::icons::Icon::Options, enabled);
        }
    })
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
    /// A part to make: its name and steps.
    pub part: Option<serde_json::Value>,
    /// Changes to the open part: {"steps": [...]}.
    pub edit: Option<serde_json::Value>,
    /// What a panel shows now.
    pub panel: Option<serde_json::Value>,
}

impl Said {
    /// One line of the program's output.
    pub fn line(&mut self, line: &str, work: &Path) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        let Ok(serde_json::Value::Object(o)) = serde_json::from_str::<serde_json::Value>(line) else {
            if self.log.len() >= 2000 {
                self.log.drain(..1000);
            }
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
            let part = o.get("part").filter(|p| p.is_object()).cloned();
            let edit = o.get("edit").filter(|p| p.is_object()).cloned();
            let panel = o.get("panel").filter(|p| p.is_object()).cloned();
            self.done = Some(Ok(Done { message: self.message.clone(), files, part, edit, panel }));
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
            Ok(s) if s.success() => Ok(Done { message: if self.message.is_empty() { "Done.".into() } else { self.message.clone() }, ..Default::default() }),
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

/// A program still going when nobody waits for it any more (Mendy closes)
/// is stopped, not left behind.
impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(mut c) = self.child.lock() {
            if let Some(c) = c.as_mut() {
                if matches!(c.try_wait(), Ok(None)) {
                    let _ = c.kill();
                }
            }
        }
    }
}

/// The program of a plugin: a relative one found in its folder first (on
/// Windows also with .exe after it).
fn program(plugin: &Plugin) -> PathBuf {
    let p = PathBuf::from(&plugin.manifest.run[0]);
    let own = plugin.dir.join(&p);
    if cfg!(windows) && p.extension().is_none() {
        let exe = own.with_extension("exe");
        if exe.is_file() {
            return exe;
        }
    }
    if p.is_relative() && p.components().count() > 1 || own.is_file() {
        return own;
    }
    // Beside Mendy itself, as `cargo run` builds the Gear Generator.
    if p.components().count() == 1 {
        if let Some(bin) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
            let near = bin.join(&p);
            for f in [near.with_extension("exe"), near] {
                if f.is_file() && (cfg!(windows) || f.extension().is_none()) {
                    return f;
                }
            }
        }
    }
    p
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
    let errors = {
        let said = said.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                let mut s = said.lock().unwrap();
                // The last lines are what is shown; a talkative program must
                // not fill the memory.
                if s.log.len() >= 2000 {
                    s.log.drain(..1000);
                }
                s.log.push(l);
            }
        })
    };
    {
        let (said, child, cancelled, work) = (said.clone(), child.clone(), cancelled.clone(), work.to_path_buf());
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                said.lock().unwrap().line(&l, &work);
            }
            let status = child.lock().unwrap().take().map(|mut c| c.wait().map_err(|e| e.to_string())).unwrap_or_else(|| Err("lost".into()));
            let cancelled = *cancelled.lock().unwrap();
            // Its last words on stderr belong in the message; a program it
            // started may hold stderr open, so not when cancelled.
            if !cancelled {
                let _ = errors.join();
            }
            said.lock().unwrap().ended(status, cancelled);
        });
    }
    Ok(Running { said, child, cancelled })
}

struct Job {
    title: String,
    run: Running,
    work: PathBuf,
    /// The steps of the part it answered, while they are being made.
    making: Option<Making>,
    /// It may change the open part; how its change went, once made.
    edits: bool,
    edited: Option<Result<usize, String>>,
    kind: JobKind,
}

/// Why a plugin was started.
#[derive(Clone, Debug, PartialEq)]
enum JobKind {
    Command,
    /// A file of its format, to open.
    Import,
    /// The model, to be written to this file in its format.
    Export(PathBuf),
}

struct Making {
    steps: Vec<serde_json::Value>,
    next: usize,
    /// None while it goes on.
    end: Option<Result<(), String>>,
    /// Made on a thread of its own, with a kernel of its own, so that the
    /// window does not stop meanwhile: how far it got, and the part made.
    built: Arc<Mutex<Built>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

#[derive(Default)]
struct Built {
    next: usize,
    /// The document made, or why it could not be.
    done: Option<Result<mendy_document::Document, String>>,
}

impl Drop for Making {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The steps of a plugin's part made into a document, now, on this thread.
pub(crate) fn build_now(name: String, steps: Vec<serde_json::Value>) -> Result<mendy_document::Document, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let built = Arc::new(Mutex::new(Built::default()));
        build_part(name, steps, built.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let done = built.lock().unwrap_or_else(|e| e.into_inner()).done.take();
        done.unwrap_or_else(|| Err("The part was not made.".into()))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (name, steps);
        Err("Plugins make parts only in the desktop program.".into())
    }
}

/// A part made by a plugin, opened in front; the one there is kept as a tab.
pub(crate) fn open_part(cad: &mut Cad, doc: mendy_document::Document) -> Result<(), String> {
    if cad.home {
        crate::commands::reset_doc(cad);
    } else if !crate::tabs::keep_front(cad) {
        return Err("Finish the current sketch or command first, then run it again.".into());
    }
    cad.doc = doc;
    cad.dirty_file = true;
    cad.needs_rebuild = true;
    cad.opening = true;
    cad.view_requests.push(crate::commands::ViewRequest::Std(crate::camera::StdView::Trimetric));
    cad.view_requests.push(crate::commands::ViewRequest::Fit);
    Ok(())
}

/// The steps of a plugin's part made into a document, on this thread.
#[cfg(not(target_arch = "wasm32"))]
fn build_part(name: String, steps: Vec<serde_json::Value>, built: Arc<Mutex<Built>>, stop: Arc<std::sync::atomic::AtomicBool>) {
    let made = (|| {
        let mut cad = Cad { home: false, ..Cad::default() };
        cad.doc.name = name;
        let mut k = mendy_kernel::Kernel::new();
        for (at, step) in steps.iter().enumerate() {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("Cancelled.".to_string());
            }
            built.lock().unwrap_or_else(|e| e.into_inner()).next = at;
            let tool = step["tool"].as_str().unwrap_or_default();
            let fail = |why: String| format!("Step {} ({}) could not be made: {why}", at + 1, if tool.is_empty() { "no tool" } else { tool });
            if !PART_TOOLS.contains(&tool) {
                return Err(fail("a plugin may not use this command.".into()));
            }
            let args = if step["args"].is_null() { serde_json::json!({}) } else { step["args"].clone() };
            let v = crate::mcp::perform(&mut cad, &mut k, tool, &args);
            if v.get("isError").is_some() {
                return Err(fail(v["content"][0]["text"].as_str().unwrap_or("it failed").to_string()));
            }
        }
        Ok(cad.doc)
    })();
    let mut b = built.lock().unwrap_or_else(|e| e.into_inner());
    b.next = steps.len();
    b.done = Some(made);
    drop(b);
    crate::platform::wake();
}

/// The inputs of a command, being asked for.
struct Dialog {
    plugin: usize,
    command: usize,
    values: serde_json::Map<String, serde_json::Value>,
    preview: preview::Preview,
    /// The ones made ready before this one (Create Another).
    list: Vec<serde_json::Map<String, serde_json::Value>>,
    /// What is picked for its selection boxes.
    picks: Picks,
}

/// The selection boxes of a dialog or panel: what each holds, and the one
/// the window's picks go to.
#[derive(Default)]
pub(crate) struct Picks {
    pub sels: std::collections::HashMap<String, Vec<crate::state::Sel>>,
    pub active: Option<String>,
    /// Their names, as shown.
    names: std::collections::HashMap<String, Vec<String>>,
    clicked: Option<String>,
    cleared: Option<String>,
    /// Where on each face it was clicked: sent as its point.
    clicks: Vec<(crate::state::Sel, bevy::math::DVec3)>,
    /// The last click looked at.
    seen: Option<bevy::math::DVec3>,
}

impl Picks {
    /// Before drawing: the active box follows the window's selection, and
    /// every box's value is what it holds.
    pub fn sync(&mut self, cad: &Cad, inputs: &[Input], values: &mut serde_json::Map<String, serde_json::Value>) {
        for i in inputs.iter().filter(|i| i.kind == "selection") {
            if self.active.as_ref() == Some(&i.id) {
                let now: Vec<crate::state::Sel> = cad.selection.iter().copied().filter(|s| edit::kind(cad, s).is_some_and(|k| edit::suits(&i.filters, k))).collect();
                // A face just clicked: where.
                if let Some(p) = cad.pick_point.filter(|p| self.seen != Some(*p)) {
                    self.seen = Some(p);
                    let far = mcp::face_distances(cad, p);
                    if let Some(s) = now.iter().find(|s| matches!(s, crate::state::Sel::Face(f) if far.get(*f).is_some_and(|d| *d < 1e-2))) {
                        self.clicks.retain(|c| c.0 != *s);
                        self.clicks.push((*s, p));
                    }
                }
                self.sels.insert(i.id.clone(), now);
            }
            let held = self.sels.get(&i.id).cloned().unwrap_or_default();
            self.names.insert(i.id.clone(), held.iter().map(|s| mcp::describe(cad, s).0).collect());
            let picked = held.iter().map(|s| {
                let mut v = edit::value(cad, s);
                if let Some((_, p)) = self.clicks.iter().find(|c| c.0 == *s) {
                    let r = |x: f64| (x * 1e4).round() / 1e4;
                    v["point"] = serde_json::json!([r(p.x), r(p.y), r(p.z)]);
                }
                v
            });
            values.insert(i.id.clone(), picked.collect::<Vec<_>>().into());
        }
    }

    /// After drawing: a box clicked takes the window's picks from now on.
    pub fn after(&mut self, cad: &mut Cad) {
        if let Some(id) = self.cleared.take() {
            self.sels.insert(id.clone(), vec![]);
            if self.active.as_ref() == Some(&id) {
                cad.selection.clear();
            }
        }
        if let Some(id) = self.clicked.take() {
            if self.active.as_ref() != Some(&id) {
                cad.selection = self.sels.get(&id).cloned().unwrap_or_default();
                self.active = Some(id);
            }
        }
    }

    /// A box that needs more picks than it has, and how many.
    pub fn missing<'a>(&self, inputs: &'a [Input], values: &serde_json::Map<String, serde_json::Value>) -> Option<(&'a Input, usize)> {
        inputs.iter().filter(|i| i.kind == "selection" && i.shown(values)).find_map(|i| {
            let want = i.min.unwrap_or(0.0).max(0.0) as usize;
            let have = self.sels.get(&i.id).map_or(0, Vec::len);
            (have < want).then_some((i, want))
        })
    }
}

/// What a plugin may do to make a part: modelling, not files or documents.
pub(crate) const PART_TOOLS: &[&str] = &[
    "create_sketch", "add_relations", "extrude", "box", "cylinder", "revolve", "fillet", "chamfer", "shell", "hole", "linear_pattern", "circular_pattern", "mirror", "reference_plane", "add_feature", "edit_feature", "set_equations", "set_dimension", "rename_feature", "suppress_feature", "show_feature", "set_appearance",
];

/// A plugin is running, or its part is being made. One that has answered
/// may still show its answer: another command then takes its place.
pub fn busy() -> bool {
    JOB.with(|j| {
        j.borrow().as_ref().is_some_and(|j| match &j.run.said().done {
            None => true,
            Some(Ok(d)) => d.part.is_some() && j.making.as_ref().is_none_or(|m| m.end.is_none()),
            Some(Err(_)) => false,
        })
    })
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

/// A chosen command: its inputs are asked for, the model is written and the
/// plugin started; a part it answers is made a step at a time.
pub fn system(mut cad: ResMut<Cad>, mut kernel: NonSendMut<KernelRes>) {
    // Test hook: MENDY_PLUGIN=<title of a plugin's command> opens it.
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        if let Ok(t) = std::env::var("MENDY_PLUGIN") {
            ask_by_title(&t);
        }
    });
    make_part(&mut cad, &mut kernel);
    make_edit(&mut cad, &mut kernel);
    formats::system(&mut cad, &kernel);
    panels::system(&mut cad, &mut kernel);
    // Allowed just now: what was asked for goes on.
    if let Some(then) = grants::take_allowed() {
        match then {
            grants::Then::Command { plugin, command } => {
                let at = plugins().iter().enumerate().find_map(|(p, pl)| (pl.manifest.name == plugin).then(|| pl.manifest.commands.iter().position(|c| c.id == command).map(|c| (p, c))).flatten());
                if let Some((p, c)) = at {
                    ASKED.with(|a| *a.borrow_mut() = Some((p, c, None)));
                }
            }
            grants::Then::Panel { plugin, panel } => panels::open(&plugin, &panel),
            grants::Then::Import { plugin, format, path } => formats::import(&mut cad, &plugin, &format, &path),
            grants::Then::Export { plugin, format } => formats::export(&mut cad, &plugin, &format),
        }
    }
    let Some((p, c, inputs)) = ASKED.with(|a| a.borrow_mut().take()) else {
        return;
    };
    let Some(plugin) = plugins().get(p).cloned() else {
        return;
    };
    let Some(cmd) = plugin.manifest.commands.get(c).cloned() else {
        return;
    };
    if inputs.is_none() && !grants::ensure(&plugin, grants::Then::Command { plugin: plugin.manifest.name.clone(), command: cmd.id.clone() }) {
        return;
    }
    if inputs.is_none() && !cmd.inputs.is_empty() {
        if !busy() {
            let mut values = GIVEN.with(|g| g.borrow().get(&(plugin.manifest.name.clone(), cmd.id.clone())).cloned()).unwrap_or_default();
            for i in cmd.inputs.iter().filter(|i| !i.group()) {
                values.entry(i.id.clone()).or_insert_with(|| i.first());
                for (name, file) in &i.option_files {
                    mendy_document::text::add_font(name, plugin.dir.join(file));
                }
            }
            // What is selected goes to the first box that takes it, as in a PropertyManager.
            let mut picks = Picks::default();
            if let Some(i) = cmd.inputs.iter().find(|i| i.kind == "selection") {
                let now: Vec<crate::state::Sel> = cad.selection.iter().copied().filter(|s| edit::kind(&cad, s).is_some_and(|k| edit::suits(&i.filters, k))).collect();
                picks.sels.insert(i.id.clone(), now);
                picks.active = Some(i.id.clone());
            }
            DIALOG.with(|d| *d.borrow_mut() = Some(Dialog { plugin: p, command: c, values, preview: Default::default(), list: vec![], picks }));
        }
        return;
    }
    if let Err(e) = run(&mut cad, &kernel, &plugin, &cmd, inputs) {
        cad.notice = Some(crate::import_ui::Notice { title: cmd.title.clone(), text: e, convert: None });
    }
}

/// A part a plugin answered: made on a thread (the window goes on), then
/// opened as a new document, built as a file that is opened is.
fn make_part(cad: &mut Cad, kernel: &mut KernelRes) {
    let _ = &kernel;
    let made = JOB.with(|j| {
        let mut j = j.borrow_mut();
        let job = j.as_mut()?;
        if job.making.is_none() {
            let Some(Ok(done)) = &job.run.said().done else { return None };
            let part = done.part.as_ref()?;
            let name = part["name"].as_str().unwrap_or("Part").to_string();
            let steps = part["steps"].as_array().cloned().unwrap_or_default();
            let built = Arc::new(Mutex::new(Built::default()));
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            #[cfg(not(target_arch = "wasm32"))]
            {
                let (n, st, b, s) = (name.clone(), steps.clone(), built.clone(), stop.clone());
                let _ = std::thread::Builder::new().name("plugin part".into()).spawn(move || build_part(n, st, b, s));
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = &name;
                built.lock().unwrap().done = Some(Err("Plugins make parts only in the desktop program.".into()));
            }
            job.making = Some(Making { steps, next: 0, end: None, built, stop });
        }
        let m = job.making.as_mut()?;
        if m.end.is_some() {
            return None;
        }
        let mut b = m.built.lock().unwrap_or_else(|e| e.into_inner());
        m.next = b.next;
        b.done.take()
    });
    let Some(made) = made else { return };
    let finish = |end: Result<(), String>| {
        JOB.with(|j| {
            if let Some(m) = j.borrow_mut().as_mut().and_then(|j| j.making.as_mut()) {
                m.end = Some(end);
            }
        })
    };
    let doc = match made {
        Ok(d) => d,
        Err(e) => {
            finish(Err(e));
            return;
        }
    };
    // A new document in front, the one there kept as a tab.
    if cad.lent || cad.loading.is_some() {
        // Once what is being built now is done.
        JOB.with(|j| {
            if let Some(m) = j.borrow_mut().as_mut().and_then(|j| j.making.as_mut()) {
                m.built.lock().unwrap_or_else(|e| e.into_inner()).done = Some(Ok(doc.clone()));
            }
        });
        return;
    }
    finish(open_part(cad, doc));
}

/// A change a plugin answered, made in the open part once it may be.
fn make_edit(cad: &mut Cad, kernel: &mut KernelRes) {
    let pending = JOB.with(|j| {
        let j = j.borrow();
        let job = j.as_ref()?;
        if job.edited.is_some() {
            return None;
        }
        let Some(Ok(done)) = &job.run.said().done else { return None };
        let edit = done.edit.clone()?;
        Some((job.edits, edit))
    });
    let Some((edits, edit)) = pending else { return };
    // Not while the model is being built on another thread.
    if cad.lent || cad.loading.is_some() {
        return;
    }
    let r = if edits {
        edit::apply(cad, &mut kernel.0, edit["steps"].as_array().map_or(&[][..], |v| v))
    } else {
        Err("It answered with changes to the part, which its plugin.json does not allow (\"edits\": true). Nothing was changed.".into())
    };
    JOB.with(|j| {
        if let Some(job) = j.borrow_mut().as_mut() {
            job.edited = Some(r);
        }
    });
}

/// "1 step", "3 steps".
pub(crate) fn steps(n: usize) -> String {
    if n == 1 { "1 step".into() } else { format!("{n} steps") }
}

/// What every request of a plugin carries: the command, the model written
/// in `format` (if any), where to work; and for one that edits, the model
/// as get_state gives it and what is selected.
pub(crate) fn request(cad: &Cad, kernel: &mendy_kernel::Kernel, plugin: &Plugin, id: &str, format: Option<Format>, work: &Path, edits: bool) -> Result<serde_json::Value, String> {
    let input = match format {
        Some(f) => {
            let bytes = crate::commands::export_bytes(cad, kernel, f)?;
            let path = work.join(format!("{}.{}", file_name(&cad.doc.name), f.ext()));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            Some(path)
        }
        None => None,
    };
    let mut request = serde_json::json!({
        "command": id,
        "input": input,
        "format": format.map(|f| f.ext()),
        "units": "mm",
        "document": cad.doc.name,
        "work_dir": work,
        "plugin_dir": plugin.dir,
        "mendy_version": env!("CARGO_PKG_VERSION"),
    });
    if edits && !cad.home {
        request["model"] = mcp::model_state(cad);
        request["selection"] = cad.selection.iter().filter(|s| edit::kind(cad, s).is_some()).map(|s| edit::value(cad, s)).collect::<Vec<_>>().into();
    }
    Ok(request)
}

fn run(cad: &mut Cad, kernel: &KernelRes, plugin: &Plugin, cmd: &PluginCommand, inputs: Option<serde_json::Map<String, serde_json::Value>>) -> Result<(), String> {
    if busy() || crate::commands::wait_for_build(cad) {
        return Ok(());
    }
    if cad.sketch.is_some() || cad.pm.is_some() || cad.needs_rebuild {
        cad.set_status("Finish the current sketch or command first.");
        return Ok(());
    }
    if cmd.edits && (cad.home || cad.in_drawing || cad.in_assembly()) {
        cad.set_status(format!("{}: open a part in front first.", cmd.title));
        return Ok(());
    }
    let work = work_dir()?;
    let format = cmd.format()?;
    let mut request = request(cad, &kernel.0, plugin, &cmd.id, format, &work, cmd.edits)?;
    if let Some(i) = inputs {
        request["inputs"] = serde_json::Value::Object(i);
    }
    let batch = BATCH.with(|b| std::mem::take(&mut *b.borrow_mut()));
    if batch.len() > 1 {
        request["batch"] = serde_json::Value::Array(batch.into_iter().map(serde_json::Value::Object).collect());
    }
    let run = start(plugin, &request, &work)?;
    JOB.with(|j| *j.borrow_mut() = Some(Job { title: cmd.title.clone(), run, work, making: None, edits: cmd.edits, edited: None, kind: JobKind::Command }));
    cad.set_status(format!("{}: running {}...", cmd.title, plugin.manifest.name));
    Ok(())
}

/// The window of a running plugin, and of its answer.
pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    grants::window(ctx);
    dialog(ctx, cad);
    let Some((title, mut said, work, making, edited, kind)) = JOB.with(|j| j.borrow().as_ref().map(|j| (j.title.clone(), j.run.said(), j.work.clone(), j.making.as_ref().map(|m| (m.next, m.steps.len(), m.end.clone())), j.edited.clone(), j.kind.clone()))) else {
        return;
    };
    // A change to the part is made after the program has answered.
    if said.done.as_ref().is_some_and(|d| d.as_ref().is_ok_and(|d| d.edit.is_some())) {
        match &edited {
            None => {
                said.done = None;
                said.message = "Changing the part…".into();
            }
            Some(Err(e)) => said.done = Some(Err(e.clone())),
            Some(Ok(n)) => {
                if let Some(Ok(d)) = &mut said.done {
                    let what = format!("The part was changed: {}, one Undo.", steps(*n));
                    d.message = if d.message.is_empty() || d.message == "Done." { what } else { format!("{}\n{what}", d.message) };
                }
            }
        }
    }
    if let JobKind::Export(path) = &kind {
        if let Some(Ok(d)) = &mut said.done {
            if d.files.is_empty() && path.exists() {
                d.files.push(path.clone());
            }
        }
    }
    // A file a plugin read for Open is opened like any other.
    if kind == JobKind::Import {
        if let Some(Ok(d)) = &said.done {
            if d.part.is_none() && !d.files.is_empty() {
                let first = d.files[0].clone();
                JOB.with(|j| *j.borrow_mut() = None);
                crate::platform::open_path(first);
                cad.set_status(format!("{title}: done"));
                return;
            }
        }
    }
    // A part is made after the program has answered.
    let part = said.done.as_ref().is_some_and(|d| d.as_ref().is_ok_and(|d| d.part.is_some()));
    if part {
        match &making {
            None | Some((_, _, None)) => {
                let (at, of) = making.map_or((0, 1), |m| (m.0, m.1.max(1)));
                said.done = None;
                said.message = format!("Making the part: step {} of {of}", (at + 1).min(of));
                said.progress = Some(at as f32 / of as f32);
            }
            Some((_, _, Some(Err(e)))) => said.done = Some(Err(e.clone())),
            Some((_, _, Some(Ok(())))) => {}
        }
    }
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
                        let mut j = j.borrow_mut();
                        if let Some(j) = j.as_mut() {
                            j.run.cancel();
                            if let Some(m) = j.making.as_mut() {
                                m.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                                m.end = Some(Err("Cancelled.".into()));
                            }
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

/// The dialog of a command's inputs: a heading with the plugin's picture,
/// choices as pictures, groups that fold, and the values with their units.
fn dialog(ctx: &egui::Context, cad: &mut Cad) {
    let Some((p, c)) = DIALOG.with(|d| d.borrow().as_ref().map(|d| (d.plugin, d.command))) else {
        return;
    };
    let Some(plugin) = plugins().get(p).cloned() else {
        DIALOG.with(|d| *d.borrow_mut() = None);
        return;
    };
    let Some(cmd) = plugin.manifest.commands.get(c).cloned() else {
        DIALOG.with(|d| *d.borrow_mut() = None);
        return;
    };
    let dir = plugin.dir.clone();
    let (mut ok, mut cancel, mut reset) = (false, false, false);
    DIALOG.with(|d| {
        let mut d = d.borrow_mut();
        let Some(d) = d.as_mut() else { return };
        d.picks.sync(cad, &cmd.inputs, &mut d.values);
        let missing = d.picks.missing(&cmd.inputs, &d.values).map(|(i, n)| format!("Pick {n} or more for {}.", if i.label.is_empty() { &i.id } else { &i.label }));
        let mut open = true;
        egui::Window::new(egui::RichText::new(&cmd.title).strong())
            .id(egui::Id::new(("plugin_inputs", p, c)))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(ctx.content_rect().center() - egui::vec2(230.0, 300.0))
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(460.0);
                        heading(ui, &dir, &plugin, &cmd);
                        ui.add_space(6.0);
                        if cmd.preview && !crate::platform::WEB {
                            let v = sent(&cmd, &d.values);
                            d.preview.show(ui, &plugin, &cmd, v);
                            ui.add_space(6.0);
                        }
                        let shown = if cmd.preview { 176.0 } else { 0.0 };
                        egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 260.0 - shown).max(240.0)).auto_shrink([false, true]).show(ui, |ui| {
                            fields(ui, &dir, &cmd.inputs, &mut d.values, &mut d.picks);
                        });
                    });
                    if !d.list.is_empty() {
                        ui.add_space(10.0);
                        ui.vertical(|ui| {
                            ui.set_width(220.0);
                            if let Some(back) = made_list(ui, &cmd, &mut d.list, &d.values) {
                                // Taken back to be changed: the one in the form goes on the list.
                                let now = sent(&cmd, &d.values);
                                d.list.push(now);
                                let mut v = back;
                                for (k, old) in &d.values {
                                    if !v.contains_key(k) {
                                        v.insert(k.clone(), old.clone());
                                    }
                                }
                                d.values = v;
                            }
                        });
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    reset = ui.button("Reset").on_hover_text("Back to the plugin's values").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        cancel = ui.button("Cancel").clicked();
                        let main = |ui: &mut egui::Ui, text: String| {
                            let r = ui.add_enabled(missing.is_none(), egui::Button::new(egui::RichText::new(text).strong()).fill(ui.visuals().selection.bg_fill));
                            r.on_disabled_hover_text(missing.clone().unwrap_or_default()).clicked()
                        };
                        if d.list.is_empty() {
                            ok = main(ui, "  OK  ".into());
                        } else {
                            let n = d.list.len() + 1;
                            ok = main(ui, format!("Generate {} ({n})", cmd.batch));
                        }
                        if !cmd.batch.is_empty() && ui.button("Create Another").on_hover_text(format!("Keep this one on a list and set up the next: Generate {} makes them all in one part, side by side.", cmd.batch)).clicked() {
                            let now = sent(&cmd, &d.values);
                            d.list.push(now);
                        }
                    });
                });
            });
        d.picks.after(cad);
        cancel |= !open || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if reset {
            d.values = cmd.inputs.iter().filter(|i| !i.group()).map(|i| (i.id.clone(), i.first())).collect();
        }
    });
    if ok || cancel {
        let d = DIALOG.with(|d| d.borrow_mut().take());
        if let (true, Some(d)) = (ok, d) {
            let sent = sent(&cmd, &d.values);
            if !d.list.is_empty() {
                let mut all = d.list.clone();
                all.push(sent.clone());
                BATCH.with(|b| *b.borrow_mut() = all);
            }
            GIVEN.with(|g| g.borrow_mut().insert((plugin.manifest.name.clone(), cmd.id.clone()), d.values.clone()));
            ASKED.with(|a| *a.borrow_mut() = Some((p, c, Some(sent))));
        }
    }
}

/// A plugin command chosen by its title, as from the menu (a test hook).
fn ask_by_title(title: &str) {
    let found = plugins().iter().enumerate().find_map(|(p, pl)| pl.manifest.commands.iter().position(|c| c.title == title).map(|c| (p, c)));
    if let Some((p, c)) = found {
        ASKED.with(|a| *a.borrow_mut() = Some((p, c, None)));
    }
}

/// The parts made ready in a dialog, beside it: the one in the form last.
/// Returns one taken off the list to be changed.
fn made_list(ui: &mut egui::Ui, cmd: &PluginCommand, list: &mut Vec<serde_json::Map<String, serde_json::Value>>, now: &serde_json::Map<String, serde_json::Value>) -> Option<serde_json::Map<String, serde_json::Value>> {
    ui.label(egui::RichText::new(format!("{} ({})", cmd.batch, list.len() + 1)).strong());
    ui.add_space(4.0);
    let (mut remove, mut edit) = (None, None);
    egui::ScrollArea::vertical().id_salt("plugin_batch").max_height((ui.ctx().content_rect().height() - 300.0).max(200.0)).auto_shrink([false, true]).show(ui, |ui| {
        let row = |ui: &mut egui::Ui, n: usize, v: &serde_json::Map<String, serde_json::Value>, current: bool| -> (bool, bool) {
            let (title, more) = summary(cmd, v);
            let (mut e, mut x) = (false, false);
            egui::Frame::new().fill(if current { ui.visuals().selection.bg_fill.gamma_multiply(0.35) } else { ui.visuals().faint_bg_color }).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{n}")).weak().monospace());
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(title).strong());
                        let more = if current { format!("{more} · this one") } else { more };
                        ui.label(egui::RichText::new(more).weak().size(11.0));
                    });
                    if !current {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            x = crate::icons::icon_button(ui, crate::icons::Icon::Cross, 16.0, None, false, true, "Take it off the list").clicked();
                            e = crate::icons::icon_button(ui, crate::icons::Icon::Sketch, 16.0, None, false, true, "Change it: back into the form").clicked();
                        });
                    }
                });
            });
            ui.add_space(3.0);
            (e, x)
        };
        for (k, v) in list.iter().enumerate() {
            let (e, x) = row(ui, k + 1, v, false);
            if e {
                edit = Some(k);
            }
            if x {
                remove = Some(k);
            }
        }
        row(ui, list.len() + 1, now, true);
    });
    if let Some(k) = remove {
        list.remove(k);
    }
    edit.map(|k| list.remove(k))
}

/// A part on the list in a few words: its first text, then its first choice.
fn summary(cmd: &PluginCommand, v: &serde_json::Map<String, serde_json::Value>) -> (String, String) {
    let of = |kind: &str| cmd.inputs.iter().filter(|i| i.kind == kind).find_map(|i| v.get(&i.id).and_then(|x| x.as_str()).map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" / ")));
    let title = of("text").filter(|t| !t.is_empty()).or_else(|| of("choice")).unwrap_or_else(|| cmd.title.clone());
    let title = if title.chars().count() > 22 { format!("{}…", title.chars().take(21).collect::<String>()) } else { title };
    let below = match of("text").filter(|t| !t.is_empty()) {
        Some(_) => of("font").or_else(|| of("choice")).unwrap_or_default(),
        // No words to tell them apart (a gear): the first numbers.
        None => cmd
            .inputs
            .iter()
            .filter(|i| matches!(i.kind.as_str(), "" | "number" | "integer") && i.shown(v))
            .filter_map(|i| v.get(&i.id).and_then(|x| x.as_f64()).map(|x| format!("{} {}{}", i.label, (x * 1000.0).round() / 1000.0, if i.unit.is_empty() { String::new() } else { format!(" {}", i.unit) })))
            .take(2)
            .collect::<Vec<_>>()
            .join(" · "),
    };
    let below = if below.chars().count() > 28 { format!("{}…", below.chars().take(27).collect::<String>()) } else { below };
    (title, below)
}

/// Only what is asked for with these values is sent.
fn sent(cmd: &PluginCommand, values: &serde_json::Map<String, serde_json::Value>) -> serde_json::Map<String, serde_json::Value> {
    let mut out: serde_json::Map<String, serde_json::Value> = values.iter().filter(|(k, _)| cmd.inputs.iter().any(|i| &i.id == *k && !i.group() && i.shown(values))).map(|(k, v)| (k.clone(), v.clone())).collect();
    // An installed font goes with its file.
    for i in cmd.inputs.iter().filter(|i| i.kind == "font" && i.shown(values)) {
        let name = values.get(&i.id).and_then(|v| v.as_str()).unwrap_or_default();
        if !i.options.iter().any(|o| o == name) {
            let file = mendy_document::text::FONTS.get(name).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            out.insert(format!("{}_file", i.id), file.into());
        }
    }
    out
}

/// The plugin's picture, the command's name and what it does.
fn heading(ui: &mut egui::Ui, dir: &Path, plugin: &Plugin, cmd: &PluginCommand) {
    ui.horizontal(|ui| {
        let icon = if cmd.icon.is_empty() { &plugin.manifest.icon } else { &cmd.icon };
        let (r, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
        if !draw_icon(ui, dir, icon, r) {
            crate::icons::paint(ui.painter(), r.shrink(6.0), crate::icons::Icon::Options, true);
        }
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(&cmd.title).size(17.0).strong());
            let by = if plugin.manifest.author.is_empty() { plugin.manifest.name.clone() } else { format!("{} · {}", plugin.manifest.name, plugin.manifest.author) };
            ui.label(egui::RichText::new(by).weak().size(11.0));
            let home = &plugin.manifest.homepage;
            if home.starts_with("https://") || home.starts_with("http://") {
                ui.hyperlink_to(egui::RichText::new("Homepage").size(11.0), home);
            }
        });
    });
    if !cmd.about.is_empty() {
        ui.add_space(2.0);
        ui.label(egui::RichText::new(&cmd.about).weak());
    }
}

/// The inputs, a group at a time.
pub(crate) fn fields(ui: &mut egui::Ui, dir: &Path, inputs: &[Input], values: &mut serde_json::Map<String, serde_json::Value>, picks: &mut Picks) {
    // Inputs before the first group, then each group with its own.
    let mut runs: Vec<(Option<&Input>, Vec<&Input>)> = vec![(None, vec![])];
    for i in inputs {
        if i.group() {
            runs.push((Some(i), vec![]));
        } else {
            runs.last_mut().unwrap().1.push(i);
        }
    }
    // Where the labels start outside a group: the value columns of every
    // group line up with it, whatever the group's indent.
    let left = ui.cursor().left();
    for (n, (group, items)) in runs.iter().enumerate() {
        if group.is_some_and(|g| !g.shown(values)) || items.iter().all(|i| !i.shown(values)) {
            continue;
        }
        match group {
            None => {
                rows(ui, dir, left, ("plugin_rows", n), items, values, picks);
            }
            Some(g) => {
                let id = ui.make_persistent_id(("plugin_group", &g.label, n));
                egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, !g.closed)
                    .show_header(ui, |ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                        draw_icon(ui, dir, &g.icon, r);
                        let l = ui.label(egui::RichText::new(&g.label).strong());
                        if !g.about.is_empty() {
                            l.on_hover_text(&g.about);
                        }
                    })
                    .body(|ui| rows(ui, dir, left, ("plugin_rows", n), items, values, picks));
            }
        }
        ui.add_space(2.0);
    }
}

/// Some inputs: choices shown as pictures across, the rest in label and value rows.
fn rows(ui: &mut egui::Ui, dir: &Path, left: f32, salt: (&str, usize), items: &[&Input], values: &mut serde_json::Map<String, serde_json::Value>, picks: &mut Picks) {
    let mut grid: Vec<&Input> = vec![];
    let flush = |ui: &mut egui::Ui, grid: &mut Vec<&Input>, values: &mut serde_json::Map<String, serde_json::Value>, k: usize| {
        if grid.is_empty() {
            return;
        }
        let label_w = (LABEL_W - (ui.cursor().left() - left)).max(60.0);
        egui::Grid::new((salt, k)).num_columns(2).spacing([12.0, 6.0]).min_row_height(22.0).show(ui, |ui| {
            for i in grid.drain(..) {
                let l = ui.horizontal(|ui| {
                    ui.set_width(label_w);
                    // The space of an icon even without one, so the labels line up.
                    let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    if !i.icon.is_empty() {
                        draw_icon(ui, dir, &i.icon, r);
                    }
                    ui.label(&i.label)
                });
                if !i.about.is_empty() {
                    l.inner.on_hover_text(&i.about);
                }
                let r = field(ui, i, values);
                if !i.about.is_empty() {
                    r.on_hover_text(&i.about);
                }
                ui.end_row();
            }
        });
    };
    for (k, i) in items.iter().enumerate() {
        if !i.shown(values) {
            continue;
        }
        if i.kind == "choice" && i.style == "tiles" {
            flush(ui, &mut grid, values, k);
            tiles(ui, dir, i, values);
        } else if i.kind == "selection" {
            flush(ui, &mut grid, values, k);
            selection_box(ui, dir, i, picks);
        } else if i.kind == "font" {
            flush(ui, &mut grid, values, k);
            let l = ui.horizontal(|ui| {
                if !i.icon.is_empty() {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    draw_icon(ui, dir, &i.icon, r);
                }
                ui.label(&i.label)
            });
            if !i.about.is_empty() {
                l.inner.on_hover_text(&i.about);
            }
            let v = values.entry(i.id.clone()).or_insert_with(|| i.first());
            let mut f = v.as_str().unwrap_or_default().to_string();
            ui.push_id(("plugin_font", &i.id), |ui| crate::font_pick::font_picker_with(ui, &mut f, &i.options));
            *v = f.into();
            ui.add_space(4.0);
        } else if i.kind == "text" && i.multiline {
            flush(ui, &mut grid, values, k);
            ui.label(&i.label);
            let v = values.entry(i.id.clone()).or_insert_with(|| i.first());
            let mut t = v.as_str().unwrap_or_default().to_string();
            let r = ui.add(egui::TextEdit::multiline(&mut t).id_salt(("plugin_text", &i.id)).desired_rows(3).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
            if !i.about.is_empty() {
                r.on_hover_text(&i.about);
            }
            *v = t.into();
            ui.add_space(4.0);
        } else {
            grid.push(i);
        }
    }
    flush(ui, &mut grid, values, items.len());
}

/// A selection box, as in a PropertyManager: what it holds, light blue
/// while the window's picks go to it; a click on it makes it so.
fn selection_box(ui: &mut egui::Ui, dir: &Path, i: &Input, picks: &mut Picks) {
    let l = ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        if !draw_icon(ui, dir, &i.icon, r) {
            crate::icons::paint(ui.painter(), r, crate::icons::Icon::PickFace, true);
        }
        ui.label(&i.label);
        let names = picks.names.get(&i.id).cloned().unwrap_or_default();
        if !names.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Clear").on_hover_text("Take them all out").clicked() {
                    picks.cleared = Some(i.id.clone());
                }
            });
        }
    });
    if !i.about.is_empty() {
        l.response.on_hover_text(&i.about);
    }
    let active = picks.active.as_ref() == Some(&i.id);
    let names = picks.names.get(&i.id).cloned().unwrap_or_default();
    let fill = if active { egui::Color32::from_rgb(214, 234, 252) } else { ui.visuals().extreme_bg_color };
    let stroke = if active { egui::Stroke::new(1.5, crate::ui::ACCENT) } else { egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color) };
    let r = egui::Frame::new().fill(fill).stroke(stroke).corner_radius(3.0).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
        ui.set_width(LABEL_W + FIELD_W);
        ui.set_min_height(44.0);
        if names.is_empty() {
            let what = if i.filters.is_empty() { "faces or edges".to_string() } else { i.filters.join(", ") };
            ui.label(egui::RichText::new(if active { format!("Pick {what} in the window") } else { format!("Click here, then pick {what}") }).weak().italics());
        }
        for n in names.iter().take(6) {
            ui.label(n);
        }
        if names.len() > 6 {
            ui.label(egui::RichText::new(format!("and {} more", names.len() - 6)).weak());
        }
    });
    if ui.interact(r.response.rect, ui.id().with(("plugin_sel", &i.id)), egui::Sense::click()).clicked() {
        picks.clicked = Some(i.id.clone());
    }
    ui.add_space(4.0);
}

/// A choice as pictures to click, its name under each.
fn tiles(ui: &mut egui::Ui, dir: &Path, i: &Input, values: &mut serde_json::Map<String, serde_json::Value>) {
    let v = values.entry(i.id.clone()).or_insert_with(|| i.first());
    let now = v.as_str().unwrap_or_default().to_string();
    if !i.label.is_empty() {
        ui.label(egui::RichText::new(&i.label).strong());
    }
    let size = egui::vec2(104.0, 96.0);
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for o in &i.options {
            let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click());
            let vis = ui.visuals();
            let on = *o == now;
            let fill = if on { vis.selection.bg_fill.gamma_multiply(0.35) } else if resp.hovered() { vis.widgets.hovered.weak_bg_fill } else { vis.extreme_bg_color };
            let stroke = if on { egui::Stroke::new(2.0, vis.selection.bg_fill) } else { egui::Stroke::new(1.0, vis.widgets.noninteractive.bg_stroke.color) };
            ui.painter().rect(r, 6.0, fill, stroke, egui::StrokeKind::Inside);
            let pic = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 38.0), egui::vec2(64.0, 64.0));
            if let Some(name) = i.option_icons.get(o) {
                draw_icon(ui, dir, name, pic);
            }
            let ink = if on { vis.strong_text_color() } else { vis.text_color() };
            ui.painter().text(egui::pos2(r.center().x, r.bottom() - 12.0), egui::Align2::CENTER_CENTER, o, egui::FontId::proportional(12.0), ink);
            if resp.clicked() {
                chosen = Some(o.clone());
            }
        }
    });
    if let Some(o) = chosen {
        *v = o.into();
    }
    ui.add_space(6.0);
}

/// Width of the label column, and of every value, so the rows line up.
const LABEL_W: f32 = 150.0;
const FIELD_W: f32 = 230.0;

/// The value of one input.
fn field(ui: &mut egui::Ui, i: &Input, values: &mut serde_json::Map<String, serde_json::Value>) -> egui::Response {
    let v = values.entry(i.id.clone()).or_insert_with(|| i.first());
    let (lo, hi) = (i.min.unwrap_or(f64::MIN), i.max.unwrap_or(f64::MAX));
    let unit = if i.unit.is_empty() { String::new() } else { format!(" {}", i.unit) };
    match i.kind.as_str() {
        "choice" => {
            let mut now = v.as_str().unwrap_or_default().to_string();
            let r = egui::ComboBox::from_id_salt(("plugin_input", &i.id)).selected_text(&now).width(FIELD_W).show_ui(ui, |ui| {
                for o in &i.options {
                    ui.selectable_value(&mut now, o.clone(), o);
                }
            });
            *v = now.into();
            r.response
        }
        "bool" => {
            let mut b = v.as_bool().unwrap_or(false);
            let r = ui.checkbox(&mut b, "");
            *v = b.into();
            r
        }
        "integer" => {
            let mut n = v.as_f64().unwrap_or(0.0).round() as i64;
            let r = ui.add_sized([FIELD_W, 20.0], egui::DragValue::new(&mut n).range(lo.max(-1e15) as i64..=hi.min(1e15) as i64).speed(0.2).suffix(unit));
            *v = n.into();
            r
        }
        "text" => {
            let mut t = v.as_str().unwrap_or_default().to_string();
            let r = ui.add(egui::TextEdit::singleline(&mut t).id_salt(("plugin_text", &i.id)).desired_width(FIELD_W));
            *v = t.into();
            r
        }
        "color" => {
            let mut c = v.as_str().and_then(color_of).unwrap_or(egui::Color32::GRAY);
            let r = ui.horizontal(|ui| {
                let r = egui::widgets::color_picker::color_edit_button_srgba(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque);
                crate::theme::swatch(ui, &r, c);
                ui.label(egui::RichText::new(format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())).monospace().weak());
                r
            });
            *v = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()).into();
            r.inner
        }
        "file" => {
            let now = v.as_str().unwrap_or_default().to_string();
            let r = ui.horizontal(|ui| {
                ui.set_width(FIELD_W);
                let name = Path::new(&now).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "None".into());
                let r = ui.add(egui::Label::new(egui::RichText::new(name).monospace()).truncate()).on_hover_text(&now);
                #[cfg(not(target_arch = "wasm32"))]
                if ui.button("Browse…").clicked() {
                    let mut pick = rfd::FileDialog::new();
                    if !i.filters.is_empty() {
                        pick = pick.add_filter(&i.label, &i.filters);
                    }
                    if let Some(f) = pick.pick_file() {
                        *v = f.to_string_lossy().to_string().into();
                    }
                }
                if !now.is_empty() && ui.small_button("✕").on_hover_text("None").clicked() {
                    *v = "".into();
                }
                r
            });
            r.inner
        }
        // An angle between two limits: a slider, with the value to type beside it.
        _ if i.unit == "°" && i.min.is_some() && i.max.is_some() => {
            let mut n = v.as_f64().unwrap_or(0.0);
            let r = ui.horizontal(|ui| {
                let box_w = 64.0;
                ui.spacing_mut().slider_width = FIELD_W - box_w - ui.spacing().item_spacing.x;
                // Whole degrees unless the plugin asks for finer steps.
                let s = egui::Slider::new(&mut n, lo..=hi).show_value(false).trailing_fill(true).step_by(i.step.unwrap_or(1.0));
                let a = ui.add(s);
                let b = ui.add_sized([box_w, 20.0], egui::DragValue::new(&mut n).range(lo..=hi).speed(i.step.unwrap_or(0.5)).max_decimals(2).suffix("°"));
                a | b
            });
            *v = n.into();
            r.inner
        }
        _ => {
            let mut n = v.as_f64().unwrap_or(0.0);
            let r = ui.add_sized([FIELD_W, 20.0], egui::DragValue::new(&mut n).range(lo..=hi).speed(i.step.unwrap_or(0.1)).max_decimals(4).suffix(unit));
            *v = n.into();
            r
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
    if folder().is_none() {
        ui.label("Plugins run only in the desktop program.");
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    crate::plugin_store::page(ui);
}

/// Where the plugins are, with buttons to open the folder and read it again.
pub fn installed_header(ui: &mut egui::Ui) {
    let Some(dir) = folder() else { return };
    let more: Vec<PathBuf> = folders().into_iter().filter(|d| *d != dir && d.is_dir()).collect();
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
    for d in &more {
        ui.label(egui::RichText::new(format!("Also: {}", d.display())).monospace().size(11.0).weak());
    }
    ui.add_space(6.0);
}

/// The plugin folders that could not be read, and why.
pub fn broken_list(ui: &mut egui::Ui) {
    let broken = with_found(|f| f.broken.clone());
    for b in &broken {
        let name = b.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        ui.label(egui::RichText::new(format!("{name}: {}", b.why)).color(egui::Color32::from_rgb(220, 70, 60)));
    }
}

/// A plugin's own picture in `rect`, if it has one.
pub fn draw_plugin_icon(ui: &egui::Ui, plugin: &Plugin, rect: egui::Rect) -> bool {
    let icon = if plugin.manifest.icon.is_empty() { plugin.manifest.commands.iter().map(|c| c.icon.clone()).find(|i| !i.is_empty()).unwrap_or_default() } else { plugin.manifest.icon.clone() };
    draw_icon(ui, &plugin.dir, &icon, rect)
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

    #[test]
    fn inputs_are_shown_by_the_choices_made() {
        let i: Input = serde_json::from_value(serde_json::json!({"id":"helix","label":"Helix angle","default":20,"unit":"°","show":{"type":["Helical","Herringbone"]}})).unwrap();
        let mut v = serde_json::Map::new();
        v.insert("type".into(), "Spur".into());
        assert!(!i.shown(&v));
        v.insert("type".into(), "Helical".into());
        assert!(i.shown(&v));
        assert_eq!(i.first(), serde_json::json!(20.0));
        let c: Input = serde_json::from_value(serde_json::json!({"id":"type","label":"Type","kind":"choice","options":["Spur","Worm"],"default":"Nope"})).unwrap();
        assert_eq!(c.first(), "Spur");
        let mut s = Said::default();
        s.line(r#"{"ok":true,"message":"Gear","part":{"name":"G","steps":[]}}"#, Path::new("/w"));
        assert_eq!(s.done.unwrap().unwrap().part.unwrap()["name"], "G");
    }

    /// Every kind of gear of the Gear Generator plugin is made by its steps.
    #[test]
    fn gear_generator_makes_every_kind() {
        let only = std::env::var("MENDY_GEAR").ok();
        for (_, label) in mendy_gear_generator::Kind::ALL {
            if only.as_deref().is_some_and(|o| !label.to_lowercase().contains(&o.to_lowercase())) {
                continue;
            }
            let t = std::time::Instant::now();
            let a = mendy_gear_generator::answer(&serde_json::json!({ "inputs": { "type": label, "module": 2, "teeth": 18, "face_width": 16, "bore": 8 } }));
            assert_eq!(a["ok"], true, "{label}: {a}");
            let mut cad = Cad { home: false, ..Cad::default() };
            let mut k = mendy_kernel::Kernel::new();
            for (n, st) in a["part"]["steps"].as_array().unwrap().iter().enumerate() {
                let tool = st["tool"].as_str().unwrap();
                assert!(PART_TOOLS.contains(&tool), "{tool}");
                let v = crate::mcp::perform(&mut cad, &mut k, tool, &st["args"]);
                assert!(v.get("isError").is_none(), "{label}, step {} {tool}: {v}", n + 1);
                if std::env::var("MENDY_GEAR_TRACE").is_ok() {
                    let m = crate::mcp::perform(&mut cad, &mut k, "mass_properties", &serde_json::json!({}));
                    let m: serde_json::Value = serde_json::from_str(m["content"][0]["text"].as_str().unwrap_or("null")).unwrap_or_default();
                    eprintln!("  {} {tool}: volume {} bodies {} box {}", n + 1, m["volume_mm3"], m["bodies"], m["bounding_box"]);
                }
            }
            let m = crate::mcp::perform(&mut cad, &mut k, "mass_properties", &serde_json::json!({}));
            let m: serde_json::Value = serde_json::from_str(m["content"][0]["text"].as_str().unwrap()).unwrap();
            let vol = m["volume_mm3"].as_f64().unwrap_or(0.0);
            eprintln!("{label}: {} mm³ in {:.1} s, {}", vol.round(), t.elapsed().as_secs_f64(), a["message"]);
            assert!(vol > 100.0, "{label}: {m}");
            if let Ok(dir) = std::env::var("MENDY_GEAR_SAVE") {
                let path = format!("{dir}/{}.mendy", a["part"]["name"].as_str().unwrap());
                crate::mcp::perform(&mut cad, &mut k, "save_document", &serde_json::json!({ "path": path }));
            }
        }
    }

    /// Gears made together are bodies apart, each as big as when made by itself.
    #[test]
    fn gear_generator_makes_a_batch() {
        let one = |v: serde_json::Value| -> serde_json::Value {
            let a = mendy_gear_generator::answer(&v);
            assert_eq!(a["ok"], true, "{a}");
            let mut cad = Cad { home: false, ..Cad::default() };
            let mut k = mendy_kernel::Kernel::new();
            for (n, st) in a["part"]["steps"].as_array().unwrap().iter().enumerate() {
                let tool = st["tool"].as_str().unwrap();
                assert!(PART_TOOLS.contains(&tool), "{tool}");
                let r = crate::mcp::perform(&mut cad, &mut k, tool, &st["args"]);
                assert!(r.get("isError").is_none(), "step {} {tool}: {r}", n + 1);
            }
            let m = crate::mcp::perform(&mut cad, &mut k, "mass_properties", &serde_json::json!({}));
            serde_json::from_str(m["content"][0]["text"].as_str().unwrap()).unwrap()
        };
        let gears = [
            serde_json::json!({ "type": "Worm Wheel", "module": 2, "teeth": 18, "face_width": 16, "bore": 8 }),
            serde_json::json!({ "type": "Worm", "module": 2, "bore": 8 }),
            serde_json::json!({ "type": "Spur", "module": 2, "teeth": 18, "face_width": 16, "bore": 8 }),
            serde_json::json!({ "type": "Helical", "module": 2, "teeth": 18, "face_width": 16, "bore": 8 }),
        ];
        let apart: f64 = gears.iter().map(|g| one(serde_json::json!({ "inputs": g }))["volume_mm3"].as_f64().unwrap()).sum();
        let all = one(serde_json::json!({ "batch": gears }));
        assert_eq!(all["bodies"], 4, "{all}");
        let vol = all["volume_mm3"].as_f64().unwrap();
        assert!((vol - apart).abs() < 1e-3 * apart, "{vol} made together, {apart} apart");
    }

    /// MENDY_PLUGIN_ANSWER: a plugin's answer saved to a file (as from the
    /// Keychain Generator), made into its part.
    #[test]
    fn a_saved_answer_makes_its_part() {
        let Ok(file) = std::env::var("MENDY_PLUGIN_ANSWER") else { return };
        let a: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        let t = std::time::Instant::now();
        for (n, st) in a["part"]["steps"].as_array().unwrap().iter().enumerate() {
            let tool = st["tool"].as_str().unwrap();
            assert!(PART_TOOLS.contains(&tool), "{tool}");
            let v = crate::mcp::perform(&mut cad, &mut k, tool, &st["args"]);
            assert!(v.get("isError").is_none(), "step {} {tool}: {v}", n + 1);
            eprintln!("  {} {tool} {:.1} s", n + 1, t.elapsed().as_secs_f64());
        }
        let m = crate::mcp::perform(&mut cad, &mut k, "mass_properties", &serde_json::json!({}));
        let m: serde_json::Value = serde_json::from_str(m["content"][0]["text"].as_str().unwrap()).unwrap();
        eprintln!("{}: {m}", a["message"]);
        let bodies = m["bodies"].as_u64().unwrap_or(0);
        if let Ok(want) = std::env::var("MENDY_PLUGIN_BODIES") {
            assert_eq!(bodies, want.parse::<u64>().unwrap(), "{m}");
        }
        if let Ok(dir) = std::env::var("MENDY_PLUGIN_SAVE") {
            let path = format!("{dir}/{}.mendy", a["part"]["name"].as_str().unwrap());
            crate::mcp::perform(&mut cad, &mut k, "save_document", &serde_json::json!({ "path": path }));
        }
    }

    /// The Workshop Kit example (examples/plugins), as Mendy runs it: its
    /// edit made in a part, its format read and written, its panel shown.
    #[cfg(unix)]
    #[test]
    fn the_workshop_kit_example_works() {
        if Command::new("python3").arg("--version").output().is_err() {
            eprintln!("no python3: skipped");
            return;
        }
        let (found, broken) = read_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins"));
        assert!(broken.is_empty(), "{broken:?}");
        let kit = found.into_iter().find(|p| p.manifest.name == "Workshop Kit").unwrap();
        let (themes, bad) = themes::read(&kit.dir, "workshop-kit", "Workshop Kit", &kit.manifest.themes);
        assert!(bad.is_empty() && themes.len() == 2, "{bad:?}");
        let ask = |cad: &Cad, k: &mendy_kernel::Kernel, id: &str, format: Option<Format>, edits: bool, more: serde_json::Value| -> Done {
            let work = work_dir().unwrap();
            let mut r = request(cad, k, &kit, id, format, &work, edits).unwrap();
            for (key, v) in more.as_object().unwrap() {
                r[key] = v.clone();
            }
            let s = wait(&start(&kit, &r, &work).unwrap());
            s.done.unwrap().unwrap_or_else(|e| panic!("{id}: {e} {:?}", s.log))
        };
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        crate::mcp::perform(&mut cad, &mut k, "box", &serde_json::json!({"corner": [0, 0, 0], "size": [40, 30, 10], "name": "Block"}));
        crate::commands::rebuild(&mut cad, &mut k);
        let volume = |cad: &mut Cad, k: &mut mendy_kernel::Kernel| {
            let m = crate::mcp::perform(cad, k, "mass_properties", &serde_json::json!({}));
            serde_json::from_str::<serde_json::Value>(m["content"][0]["text"].as_str().unwrap()).unwrap()["volume_mm3"].as_f64().unwrap()
        };
        let before = volume(&mut cad, &mut k);
        // Round Edges: an edge picked, rounded as one step to undo.
        let edge = edit::value(&cad, &edit::resolve(&cad, &["edge".into()], &serde_json::json!([20, 0, 10])).unwrap());
        let d = ask(&cad, &k, "round", None, true, serde_json::json!({"inputs": {"edges": [edge], "radius": 3}}));
        let steps = d.edit.unwrap()["steps"].as_array().unwrap().clone();
        let undo = cad.undo.len();
        assert_eq!(edit::apply(&mut cad, &mut k, &steps), Ok(1));
        assert_eq!(cad.undo.len(), undo + 1);
        let rounded = volume(&mut cad, &mut k);
        let cut = 40.0 * 9.0 * (1.0 - std::f64::consts::PI / 4.0);
        assert!((before - rounded - cut).abs() < 1.0, "{before} -> {rounded}");
        // Pad on Face: on the top, standing up.
        let top = edit::value(&cad, &edit::resolve(&cad, &["face".into()], &serde_json::json!([20, 20, 10])).unwrap());
        let d = ask(&cad, &k, "pad", None, true, serde_json::json!({"inputs": {"faces": [top], "diameter": 10, "height": 3}}));
        assert_eq!(edit::apply(&mut cad, &mut k, d.edit.unwrap()["steps"].as_array().unwrap()), Ok(1));
        let padded = volume(&mut cad, &mut k);
        assert!((padded - rounded - std::f64::consts::PI * 25.0 * 3.0).abs() < 1.0, "{rounded} -> {padded}");
        // Export: its bounding box.
        let out = work_dir().unwrap().join("block.boxes");
        ask(&cad, &k, "boxes", Some(Format::Stl), false, serde_json::json!({"action": "export", "output": out}));
        let written = std::fs::read_to_string(&out).unwrap();
        let nums: Vec<f64> = written.lines().nth(1).unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
        assert_eq!(nums.len(), 6);
        assert!((nums[3] - 40.0).abs() < 1e-3 && (nums[5] - 13.0).abs() < 1e-3, "{written}");
        // Import: two boxes, made a part.
        let file = work_dir().unwrap().join("two.boxes");
        std::fs::write(&file, "0 0 0 10 10 10\n# a comment\n20,0,0, 5,5,5\n").unwrap();
        let d = ask(&cad, &k, "boxes", None, false, serde_json::json!({"action": "import", "input": file}));
        let part = d.part.unwrap();
        let doc = build_now(part["name"].as_str().unwrap().into(), part["steps"].as_array().unwrap().clone()).unwrap();
        assert_eq!(doc.name, "two");
        // Its panel: a table of the size, a live field, a button.
        let d = ask(&cad, &k, "info", Some(Format::Stl), false, serde_json::json!({"panel": {"id": "info", "event": {"type": "open"}, "values": {"density": 2.7}}}));
        let items = d.panel.unwrap()["items"].as_array().unwrap().clone();
        assert!(items.iter().any(|i| i["kind"] == "table" && i["rows"][0][1] == 40.0), "{items:?}");
        assert!(items.iter().any(|i| i["text"].as_str().is_some_and(|t| t.starts_with("Mass"))));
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
        Plugin { dir, manifest: Manifest { name: name.into(), version: String::new(), about: String::new(), run: vec!["sh".into(), "run.sh".into()], commands: vec![], ..Default::default() } }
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

