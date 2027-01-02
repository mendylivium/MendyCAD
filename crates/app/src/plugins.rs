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
//! With `"edits": "assembly"` it changes assemblies: it places, makes, mates
//! and removes components. What it made it knows again by tags, what it must
//! remember it keeps in the document (`"data"`), and with `"follows": true`
//! it is run again when the user changes the assembly (`follows`). With
//! `"asks": true` it may ask about the model while it runs. An input of kind
//! "points" asks for points in space (`points`).
//! One with `"draws": true` may answer `"drawing"`: sheets of its own (`draw`).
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
pub use edit::Edits;

pub mod draw;
pub mod edit;
pub mod feature;
pub(crate) mod follows;
pub mod library;
pub mod formats;
pub mod grants;
pub mod panels;
pub mod points;
mod preview;
pub mod shelf;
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
    pub fn overlaps(_: &Cad, _: &[mendy_kernel::extra::Clash]) -> Value {
        json!({})
    }
    pub mod tools {
        pub fn unsaved(_: &crate::state::Cad) -> bool {
            true
        }
    }
}
use crate::state::Cad;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub version: String,
    /// The oldest Mendy it works with, like "0.21".
    #[serde(default)]
    pub mendy: String,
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
    /// Parts it brings, in a pane to drag them from.
    #[serde(default)]
    pub library: Option<library::Library>,
    /// Skills for the AI: files (Markdown, in its folder) that say how to
    /// work with its commands.
    #[serde(default)]
    pub skills: Vec<String>,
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
    /// It may change the open part or assembly: it is sent the model and
    /// may answer `"edit": {"steps": [...]}`.
    #[serde(default)]
    pub edits: Edits,
    /// It may answer with sheets for the drawing of the model.
    #[serde(default)]
    pub draws: bool,
    /// It is run again when the user changes an assembly it keeps data in.
    #[serde(default)]
    pub follows: bool,
    /// What it makes is a feature of this name ("Route": Route1, Route2...)
    /// in the tree, made again when it is edited (see `feature`).
    #[serde(default)]
    pub feature: String,
    /// It asks about the model while it runs: its input stays open for the
    /// answers.
    #[serde(default)]
    pub asks: bool,
    /// The CommandManager tab of its button: "Plugins" (the default), one
    /// of Mendy's ("Features", "Sketch", "Surfaces", "Sheet Metal",
    /// "Weldments", "Assembly", "Evaluate", "Render Tools"), or "none";
    /// any other name is a tab of its own.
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
    /// kinds in `filters`: face, edge, body, feature, sketch, plane,
    /// component; `min` and `max` count them), "points" (points in space;
    /// `path` joins them), or "group": a heading that can be folded, over
    /// the inputs up to the next one.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub default: serde_json::Value,
    /// What features have that were made before the plugin had this input,
    /// when that is not the default: they stay as they were.
    #[serde(default)]
    pub before: serde_json::Value,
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
    /// Points: the components made for them have these tags, with the number
    /// of the point: "valve" for valve1, valve1in, valve2... One of them
    /// deleted takes its point out, and the feature is made again.
    #[serde(default)]
    pub makes: String,
    /// A text with a value for each point of that input, between commas.
    #[serde(default)]
    pub each: String,
    /// Points: joined by lines, each square to the last in the open.
    #[serde(default)]
    pub path: bool,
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
            "selection" | "points" => serde_json::Value::Array(vec![]),
            _ => self.default.as_f64().unwrap_or(self.min.unwrap_or(0.0)).into(),
        }
    }

    /// Its value in a feature that was made without it.
    fn absent(&self) -> serde_json::Value {
        if self.before.is_null() { self.first() } else { self.before.clone() }
    }

    /// Picked in the window, not typed.
    pub fn picked(&self) -> bool {
        matches!(self.kind.as_str(), "selection" | "points")
    }

    pub fn group(&self) -> bool {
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

/// The same for a painter of any layer.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn icon_on(p: &egui::Painter, dir: &Path, name: &str, rect: egui::Rect) -> bool {
    if let Some(i) = builtin_icon(name) {
        crate::icons::paint(p, rect, i, true);
        return true;
    }
    let Some(t) = Some(name).filter(|n| !n.is_empty()).and_then(|n| picture(p.ctx(), dir, n)) else { return false };
    p.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    true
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

/// The picture of the plugin command that made a feature, over its row.
pub fn row_icon(ui: &egui::Ui, f: &mendy_document::plugin::PluginFeature, r: egui::Rect) {
    let Some((p, c)) = feature::command_of(f) else { return };
    let name = if c.icon.is_empty() { &p.manifest.icon } else { &c.icon };
    if name.is_empty() {
        return;
    }
    ui.painter().rect_filled(r, 0.0, egui::Color32::from_rgb(250, 250, 251));
    draw_icon(ui, &p.dir, name, r);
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

    pub fn is_feature(&self) -> bool {
        !self.feature.is_empty()
    }

    /// Can it be used on what is in front?
    fn fits(&self, cad: &Cad) -> bool {
        !self.edits.any() || self.edits.fits(cad)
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
        "glb" => Format::Glb,
        f => return Err(format!("the format \"{f}\" is not known (3mf, stl, step, obj, ifc or glb)")),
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
    /// Inputs given for the command asked for next.
    static PRESET: RefCell<Option<serde_json::Map<String, serde_json::Value>>> = const { RefCell::new(None) };
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
    /// The inputs of each part asked for together (Generate), for the run.
    static BATCH: RefCell<Vec<serde_json::Map<String, serde_json::Value>>> = const { RefCell::new(Vec::new()) };
}

/// Where plugins are put.
pub fn folder() -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("plugins"))
}

/// Where a plugin may keep files of the user: its own folder is replaced by
/// each update, this one never.
pub(crate) fn kept(plugin: &Plugin) -> Option<PathBuf> {
    Some(crate::recent::dir()?.join("plugin-files").join(plugin.dir.file_name()?))
}

/// The folders read: the user's, those that came with Mendy (next to the
/// program) and those named by MENDY_PLUGINS.
fn folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = folder().into_iter().collect();
    if let Some(bin) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        v.push(bin.join("plugins"));
        // Linux, installed in ~/.local/bin by install.sh.
        v.push(bin.join("../lib/mendy-cad/plugins"));
        // A Mac: within the program's own folder.
        if crate::mac::MAC {
            v.push(bin.join("../Resources/plugins"));
        }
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

/// Does a plugin made for version `needs` have to wait for a newer Mendy?
fn too_new(needs: &str, have: &str) -> bool {
    let parts = |v: &str| v.trim().split('.').map(|n| n.parse::<u64>().unwrap_or(0)).chain(std::iter::repeat(0)).take(3).collect::<Vec<_>>();
    parts(needs) > parts(have)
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
            Ok(m) if too_new(&m.mendy, env!("CARGO_PKG_VERSION")) => broken.push(Broken { dir, why: format!("{} needs Mendy CAD {} or newer; this is {}", m.name, m.mendy, env!("CARGO_PKG_VERSION")) }),
            Ok(m) if m.run.is_empty() => broken.push(Broken { dir, why: "\"run\" names no program".into() }),
            Ok(m) => match m.commands.iter().find_map(|c| c.format().err()).or_else(|| formats::check(&m)).or_else(|| panels::check(&m)).or_else(|| library::check(&m)) {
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

/// A command asked for with some of its inputs given (from a library).
fn ask(plugin: &str, command: &str, inputs: serde_json::Map<String, serde_json::Value>) {
    let at = plugins().iter().enumerate().find_map(|(p, pl)| (pl.manifest.name == plugin).then(|| pl.manifest.commands.iter().position(|c| c.id == command).map(|c| (p, c))).flatten());
    if let Some((p, c)) = at {
        PRESET.with(|x| *x.borrow_mut() = Some(inputs));
        ASKED.with(|a| *a.borrow_mut() = Some((p, c, None)));
    }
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

/// Mendy's tabs, in parts and in assemblies.
const TABS: &[&str] = &["Features", "Sketch", "Surfaces", "Sheet Metal", "Weldments", "Evaluate", "Simulation", "CAM", "Render Tools", "Plugins", "Assembly"];

/// The tab with a plugin's button of this name.
pub fn tab_with(cad: &Cad, label: &str) -> Option<String> {
    with_found(|f| {
        f.plugins.iter().find_map(|p| {
            let c = p.manifest.commands.iter().find(|c| c.title == label && c.fits(cad)).and_then(ribbon_tab).map(str::to_string);
            let shelf = || p.manifest.library.as_ref().filter(|_| library::title(p).as_deref() == Some(label)).map(|l| if l.ribbon.trim().is_empty() { "Plugins".to_string() } else { l.ribbon.trim().to_string() });
            c.or_else(shelf)
        })
    })
}

/// The tabs plugins bring that have something for what is in front.
pub fn own_tabs(cad: &Cad) -> Vec<String> {
    let mut tabs: Vec<String> = vec![];
    with_found(|f| {
        for p in &f.plugins {
            let commands = p.manifest.commands.iter().filter(|c| c.fits(cad)).filter_map(ribbon_tab);
            let panels = p.manifest.panels.iter().filter(|d| !d.edits.any() || d.edits.fits(cad)).map(|d| d.ribbon.trim());
            let library = p.manifest.library.iter().filter(|l| library::fits(cad, p, l)).map(|l| l.ribbon.trim());
            for t in commands.chain(panels).chain(library) {
                let known = |x: &str| x.eq_ignore_ascii_case(t);
                if !t.is_empty() && !t.eq_ignore_ascii_case("none") && !TABS.iter().any(|x| known(x)) && !tabs.iter().any(|x| known(x)) {
                    tabs.push(t.to_string());
                }
            }
        }
    });
    tabs
}

/// Whether the Plugins tab has anything: it shows every plugin there is.
pub fn has_ribbon() -> bool {
    with_found(|f| !f.plugins.is_empty())
}

/// The tabs a plugin has buttons in, other than Plugins.
fn tabs_of(p: &Plugin) -> Vec<&str> {
    let m = &p.manifest;
    let mut all: Vec<&str> = m.commands.iter().filter_map(ribbon_tab).chain(m.panels.iter().map(|d| d.ribbon.trim())).chain(m.library.iter().map(|l| l.ribbon.trim())).collect();
    all.retain(|t| !t.is_empty() && !t.eq_ignore_ascii_case("none") && !t.eq_ignore_ascii_case("Plugins"));
    all
}

/// A plugin whose buttons are elsewhere, in the Plugins tab: a click goes
/// to its tab, or to the list of plugins when it has none.
fn way_to(ui: &mut egui::Ui, cad: &mut Cad, plugin: &Plugin, size: f32) {
    let m = &plugin.manifest;
    let tabs = tabs_of(plugin);
    let own = own_tabs(cad);
    let mine = tabs.iter().find_map(|t| own.iter().find(|o| o.eq_ignore_ascii_case(t))).cloned();
    let ours = tabs.iter().find_map(|t| crate::state::CmTab::ALL.into_iter().find(|c| c.name().eq_ignore_ascii_case(t))).filter(|_| !cad.in_assembly());
    let elsewhere = tabs.iter().any(|t| !TABS.iter().any(|x| x.eq_ignore_ascii_case(t)));
    let what = match (&mine, ours) {
        (Some(t), _) => format!("Its commands are in the {t} tab: click to go there."),
        (None, Some(t)) => format!("Its commands are in the {} tab: click to go there.", t.name()),
        (None, None) if elsewhere && !cad.in_assembly() => "Its commands work in an assembly.".to_string(),
        (None, None) if elsewhere => "Its commands work in a part.".to_string(),
        (None, None) => "It is installed. Click for the list of plugins.".to_string(),
    };
    let tip = if m.about.is_empty() { what.clone() } else { format!("{}\n{what}", m.about) };
    if !ribbon_button(ui, plugin, &m.icon, &m.name, size, false, true, &tip).clicked() {
        return;
    }
    match (mine, ours) {
        (Some(t), _) => cad.plugin_tab = Some(t),
        (None, Some(t)) => (cad.cm_tab, cad.plugin_tab) = (t, None),
        (None, None) if elsewhere => cad.set_status(what),
        (None, None) => crate::prefs_ui::open(cad, crate::prefs_ui::Page::Plugins),
    }
}

/// The plugins' buttons in a tab of the CommandManager: in "Plugins" a
/// group for each plugin, with its panels; in one of Mendy's tabs, the
/// commands put there, after its own.
pub fn ribbon(ui: &mut egui::Ui, cad: &mut Cad, tab: &str, size: f32) {
    let shared = tab == "Plugins";
    let own = shared || !TABS.iter().any(|t| t.eq_ignore_ascii_case(tab));
    let mut first = true;
    for (p, plugin) in plugins().iter().enumerate() {
        let cmds: Vec<(usize, &PluginCommand)> = plugin.manifest.commands.iter().enumerate().filter(|(_, c)| ribbon_tab(c).is_some_and(|t| t.eq_ignore_ascii_case(tab))).collect();
        // In a tab of its own, only what is of use now.
        let cmds: Vec<(usize, &PluginCommand)> = cmds.into_iter().filter(|(_, c)| shared || c.fits(cad)).collect();
        let at = |d: &panels::PanelDef| if d.ribbon.trim().is_empty() { shared } else { d.ribbon.trim().eq_ignore_ascii_case(tab) };
        let panels: Vec<&panels::PanelDef> = plugin.manifest.panels.iter().filter(|d| at(d)).collect();
        let here = |r: &str| if r.trim().is_empty() { shared } else { r.trim().eq_ignore_ascii_case(tab) };
        let library = plugin.manifest.library.as_ref().filter(|l| here(&l.ribbon) && library::fits(cad, plugin, l));
        if cmds.is_empty() && panels.is_empty() && library.is_none() {
            // All that is installed can be seen in the Plugins tab.
            if shared {
                if !first {
                    ui.separator();
                }
                first = false;
                way_to(ui, cad, plugin, size);
            }
            continue;
        }
        if !first || !own {
            ui.separator();
        }
        first = false;
        for (c, cmd) in cmds {
            let icon = if cmd.icon.is_empty() { plugin.manifest.icon.clone() } else { cmd.icon.clone() };
            let tip = if cmd.about.is_empty() { format!("Plugin: {}", plugin.manifest.name) } else { format!("{}\nPlugin: {}", cmd.about, plugin.manifest.name) };
            if ribbon_button(ui, plugin, &icon, &cmd.title, size, false, !busy() && !feature::open() && cmd.fits(cad), &tip).clicked() {
                ASKED.with(|a| *a.borrow_mut() = Some((p, c, None)));
            }
        }
        if let (Some(l), Some(name)) = (library, library::title(plugin)) {
            let icon = if l.icon.is_empty() { &plugin.manifest.icon } else { &l.icon };
            let on = library::is_open(&plugin.manifest.name);
            if ribbon_button(ui, plugin, icon, &name, size, on, true, "Shows or hides its parts, to drag into the assembly.").clicked() {
                library::toggle(&plugin.manifest.name);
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
    /// What it asked about the model, not yet answered.
    pub asks: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub message: String,
    pub files: Vec<PathBuf>,
    /// A part to make: its name and steps.
    pub part: Option<serde_json::Value>,
    /// Changes to the open part or assembly: {"steps": [...], "data": ...}.
    pub edit: Option<serde_json::Value>,
    /// What a panel shows now.
    pub panel: Option<serde_json::Value>,
    /// Sheets for the drawing of the model: {"name", "steps": [...]}.
    pub drawing: Option<serde_json::Value>,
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
        if o.contains_key("ask") {
            self.asks.push(serde_json::Value::Object(o));
            crate::platform::wake();
            return;
        }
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
            self.done = Some(Ok(Done { message: self.message.clone(), files, part, edit, panel, drawing: o.get("drawing").filter(|d| d.is_object()).cloned() }));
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
    /// Its input, while it may ask.
    input: Option<std::sync::mpsc::Sender<String>>,
    /// The interference it asked for, and the number of its question.
    checking: Mutex<Option<(serde_json::Value, crate::evaluate::Overlaps)>>,
}

/// What a running plugin may ask about the model: `{"ask": "list_faces",
/// "args": {...}, "id": 1}`.
const ASKS: &[&str] = &["get_state", "list_faces", "list_edges", "get_feature", "list_dimensions", "list_equations", "list_configurations", "measure", "mass_properties", "check_interference"];

impl Running {
    /// Answers what the program asked: `{"answer": id, "result": ...}` or
    /// `{"answer": id, "error": "..."}`, a line each, on its input.
    pub fn pump(&self, cad: &mut Cad, kernel: &mut mendy_kernel::Kernel) {
        if cad.lent || cad.loading.is_some() {
            return;
        }
        // What takes long goes on on other threads, and is looked at again.
        let mut checking = self.checking.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((id, job)) = &*checking {
            let Some(r) = job.take(cad) else {
                let (done, total) = job.far();
                if total > 0 {
                    self.said.lock().unwrap_or_else(|e| e.into_inner()).message = format!("Interference: {done} / {total}");
                }
                return;
            };
            let line = match r {
                Ok(v) => serde_json::json!({"answer": id, "result": mcp::overlaps(cad, &v)}),
                Err(e) => serde_json::json!({"answer": id, "error": e}),
            };
            if let Some(input) = &self.input {
                let _ = input.send(line.to_string());
            }
            *checking = None;
        }
        let mut asks = std::mem::take(&mut self.said.lock().unwrap_or_else(|e| e.into_inner()).asks);
        if let Some(n) = asks.iter().position(|a| a["ask"] == "check_interference").filter(|_| self.input.is_some()) {
            // Those after it wait for it.
            let rest = asks.split_off(n + 1);
            if let Some(a) = asks.pop() {
                crate::assembly::sync(cad, kernel);
                *checking = Some((a["id"].clone(), crate::evaluate::Overlaps::start(cad, kernel)));
            }
            self.said.lock().unwrap_or_else(|e| e.into_inner()).asks.splice(0..0, rest);
        }
        drop(checking);
        for a in asks {
            let Some(input) = &self.input else {
                self.said.lock().unwrap_or_else(|e| e.into_inner()).log.push("It asked about the model without \"asks\": true in its plugin.json.".into());
                return;
            };
            let tool = a["ask"].as_str().unwrap_or_default();
            let r = if ASKS.contains(&tool) {
                let args = if a["args"].is_null() { serde_json::json!({}) } else { a["args"].clone() };
                let v = mcp::perform(cad, kernel, tool, &args);
                let text = v["content"][0]["text"].as_str().unwrap_or_default().to_string();
                if v.get("isError").is_some() { Err(text) } else { Ok(serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text))) }
            } else {
                Err(format!("A plugin may not ask {tool}: only {}.", ASKS.join(", ")))
            };
            let line = match r {
                Ok(v) => serde_json::json!({"answer": a["id"], "result": v}),
                Err(e) => serde_json::json!({"answer": a["id"], "error": e}),
            };
            let _ = input.send(line.to_string());
        }
    }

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
    start_asking(plugin, request, work, false)
}

/// The same, for one that may ask about the model while it runs: its input
/// is not closed after the request, but when it is done with.
pub fn start_asking(plugin: &Plugin, request: &serde_json::Value, work: &Path, asks: bool) -> Result<Running, String> {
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
    let (input, lines) = std::sync::mpsc::channel::<String>();
    let _ = input.send(line);
    let input = asks.then_some(input);
    std::thread::spawn(move || {
        for l in lines {
            if writeln!(stdin, "{l}").and_then(|_| stdin.flush()).is_err() {
                break;
            }
        }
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
            crate::platform::wake();
        });
    }
    Ok(Running { said, child, cancelled, input, checking: Mutex::new(None) })
}

struct Job {
    title: String,
    run: Running,
    work: PathBuf,
    /// The steps of the part it answered, while they are being made.
    making: Option<Making>,
    /// The plugin and what it may change; how its change went, once made.
    plugin: (String, PathBuf),
    edits: Edits,
    edited: Option<Result<String, String>>,
    /// The command, if it may draw, and what became of its drawing.
    draws: Option<String>,
    drawn: Option<Result<String, String>>,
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

/// Parts made of steps, by them: a plugin asks for the same ones again with
/// each change of its inputs.
#[cfg(not(target_arch = "wasm32"))]
static MADE: Mutex<std::collections::BTreeMap<(String, String), mendy_document::Document>> = Mutex::new(std::collections::BTreeMap::new());

#[cfg(not(target_arch = "wasm32"))]
fn part_key(name: &str, steps: &[serde_json::Value]) -> (String, String) {
    (name.to_string(), serde_json::to_string(steps).unwrap_or_default())
}

/// Several parts made at once, so that [`build_now`] has them. What goes
/// wrong with one is told when it is asked for.
pub(crate) fn build_ahead(parts: Vec<(String, Vec<serde_json::Value>)>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut want: Vec<(String, Vec<serde_json::Value>)> = vec![];
        for (n, s) in parts {
            let known = MADE.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&part_key(&n, &s));
            if !known && !want.iter().any(|w| w.0 == n && w.1 == s) {
                want.push((n, s));
            }
        }
        if want.len() < 2 {
            return;
        }
        // Those of many steps first: they take the longest.
        want.sort_by_key(|w| std::cmp::Reverse(w.1.len()));
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..mendy_kernel::workers().min(want.len()) {
                s.spawn(|| {
                    while let Some((n, steps)) = want.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let _ = std::panic::catch_unwind(|| build_now(n.clone(), steps.clone()));
                    }
                });
            }
        });
    }
    #[cfg(target_arch = "wasm32")]
    let _ = parts;
}

/// Whether a step can do without the faces and edges of the part so far.
fn picks_nothing(step: &serde_json::Value) -> bool {
    let a = &step["args"];
    match step["tool"].as_str().unwrap_or_default() {
        "create_sketch" => a["plane"].is_string(),
        "extrude" | "revolve" => a["to"].is_null(),
        "box" | "cylinder" | "rename_feature" => true,
        "set_appearance" => a.as_object().is_some_and(|a| a.keys().all(|k| matches!(k.as_str(), "color" | "feature" | "appearance"))),
        _ => false,
    }
}

/// The steps of a plugin's part made into a document, now, on this thread.
pub(crate) fn build_now(name: String, steps: Vec<serde_json::Value>) -> Result<mendy_document::Document, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let key = part_key(&name, &steps);
        if let Some(d) = MADE.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return Ok(d.clone());
        }
        let built = Arc::new(Mutex::new(Built::default()));
        build_part(name, steps, built.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let done = built.lock().unwrap_or_else(|e| e.into_inner()).done.take();
        let done = done.unwrap_or_else(|| Err("The part was not made.".into()));
        if let Ok(d) = &done {
            let mut all = MADE.lock().unwrap_or_else(|e| e.into_inner());
            if all.len() >= 200 {
                all.clear();
            }
            all.insert(key, d.clone());
        }
        done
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
            // Its faces and edges are worked out when the next step picks some.
            k.unseen = steps.get(at + 1).is_none_or(picks_nothing);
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
    /// The points of its "points" boxes, and one box's changed by hand.
    points: std::collections::HashMap<String, Vec<points::Spot>>,
    typed: Option<(String, Vec<points::Spot>)>,
    /// Frames in which the group of the active box is opened and shown.
    unfold: u8,
}

impl Picks {
    /// Before drawing: the active box follows the window's selection, and
    /// every box's value is what it holds.
    pub fn sync(&mut self, cad: &mut Cad, inputs: &[Input], values: &mut serde_json::Map<String, serde_json::Value>) {
        for i in inputs.iter().filter(|i| i.kind == "points") {
            if self.active.as_ref() == Some(&i.id) && i.shown(values) {
                let max = i.max.map(|m| m.max(0.0) as usize);
                match cad.points.as_mut().filter(|p| p.owner == i.id) {
                    Some(p) => {
                        p.alive();
                        self.points.insert(i.id.clone(), p.spots.clone());
                    }
                    None => cad.points = Some(Box::new(points::Picking::new(&i.id, self.points.get(&i.id).cloned().unwrap_or_default(), i.path, max))),
                }
            }
            let v: Vec<serde_json::Value> = self.points.get(&i.id).into_iter().flatten().map(|s| s.value(cad)).collect();
            values.insert(i.id.clone(), v.into());
        }
        let cad = &*cad;
        for i in inputs.iter().filter(|i| i.kind == "selection") {
            if self.active.as_ref() == Some(&i.id) {
                let mut now: Vec<crate::state::Sel> = vec![];
                for s in cad.selection.iter().filter_map(|s| edit::taken(cad, &i.filters, s)) {
                    if !now.contains(&s) {
                        now.push(s);
                    }
                }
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
        if let Some((id, spots)) = self.typed.take() {
            if let Some(p) = cad.points.as_mut().filter(|p| p.owner == id) {
                p.spots.clone_from(&spots);
            }
            self.points.insert(id, spots);
        }
        if let Some(id) = self.cleared.take() {
            self.sels.insert(id.clone(), vec![]);
            if self.active.as_ref() == Some(&id) {
                cad.selection.clear();
            }
        }
        if let Some(id) = self.clicked.take() {
            if self.active.as_ref() != Some(&id) {
                // Only points take clicks while they are picked.
                cad.points = None;
                cad.selection = self.sels.get(&id).cloned().unwrap_or_default();
                self.active = Some(id);
            }
        }
    }

    /// A box that needs more picks than it has, and how many.
    pub fn missing<'a>(&self, inputs: &'a [Input], values: &serde_json::Map<String, serde_json::Value>) -> Option<(&'a Input, usize)> {
        inputs.iter().filter(|i| i.picked() && i.shown(values)).find_map(|i| {
            let want = i.min.unwrap_or(0.0).max(0.0) as usize;
            let have = if i.kind == "points" { self.points.get(&i.id).map_or(0, Vec::len) } else { self.sels.get(&i.id).map_or(0, Vec::len) };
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
    // Two that start at once have a folder each.
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = std::env::temp_dir().join("mendy-plugins").join(format!("{}-{stamp}-{}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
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
    points::tick(&mut cad);
    feature::system(&mut cad, &mut kernel);
    library::system(&mut cad, &mut kernel);
    JOB.with(|j| {
        if let Some(j) = j.borrow().as_ref() {
            j.run.pump(&mut cad, &mut kernel.0);
        }
    });
    make_part(&mut cad, &mut kernel);
    make_edit(&mut cad, &mut kernel);
    make_drawing(&mut cad, &mut kernel);
    formats::system(&mut cad, &kernel);
    panels::system(&mut cad, &mut kernel);
    if DIALOG.with(|d| d.borrow().is_none()) && !feature::open() {
        follows::system(&mut cad, &mut kernel);
    }
    // Allowed just now: what was asked for goes on.
    if let Some(then) = grants::take_allowed() {
        match then {
            grants::Then::Command { plugin, command } => {
                let at = plugins().iter().enumerate().find_map(|(p, pl)| (pl.manifest.name == plugin).then(|| pl.manifest.commands.iter().position(|c| c.id == command).map(|c| (p, c))).flatten());
                if let Some((p, c)) = at {
                    ASKED.with(|a| *a.borrow_mut() = Some((p, c, None)));
                }
            }
            grants::Then::Edit { id } => feature::ask_edit(id),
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
    if inputs.is_none() && feature::docked(&cmd) {
        let mut given = GIVEN.with(|g| g.borrow().get(&(plugin.manifest.name.clone(), cmd.id.clone())).cloned());
        if let Some(p) = PRESET.with(|p| p.borrow_mut().take()) {
            given.get_or_insert_default().extend(p);
        }
        feature::begin(&mut cad, &plugin, &cmd, given, None, None);
        return;
    }
    if inputs.is_none() && !cmd.inputs.is_empty() {
        if !busy() {
            let mut values = GIVEN.with(|g| g.borrow().get(&(plugin.manifest.name.clone(), cmd.id.clone())).cloned()).unwrap_or_default();
            values.extend(PRESET.with(|p| p.borrow_mut().take()).unwrap_or_default());
            for i in cmd.inputs.iter().filter(|i| !i.group()) {
                values.entry(i.id.clone()).or_insert_with(|| i.first());
                for (name, file) in &i.option_files {
                    mendy_document::text::add_font(name, plugin.dir.join(file));
                }
            }
            // What is selected goes to the first box that takes it, as in a PropertyManager.
            let mut picks = Picks::default();
            if let Some(i) = cmd.inputs.iter().find(|i| i.picked()) {
                if i.kind == "selection" {
                    let now: Vec<crate::state::Sel> = cad.selection.iter().filter_map(|s| edit::taken(&cad, &i.filters, s)).collect();
                    picks.sels.insert(i.id.clone(), now);
                }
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

/// The sheets a plugin answered, drawn once the model is as it left it.
fn make_drawing(cad: &mut Cad, kernel: &mut KernelRes) {
    if cad.lent || cad.loading.is_some() || cad.needs_rebuild {
        return;
    }
    let pending = JOB.with(|j| {
        let j = j.borrow();
        let job = j.as_ref().filter(|j| j.drawn.is_none())?;
        let Some(Ok(done)) = &job.run.said().done else { return None };
        // After its changes, and after its part was opened.
        let waits = done.edit.is_some() && !matches!(job.edited, Some(Ok(_))) || done.part.is_some() && !job.making.as_ref().is_some_and(|m| matches!(m.end, Some(Ok(()))));
        done.drawing.clone().filter(|_| !waits).map(|d| (job.plugin.0.clone(), job.draws.clone(), d))
    });
    let Some((plugin, command, d)) = pending else { return };
    let r = command.ok_or_else(|| draw::NOT_ALLOWED.to_string()).and_then(|c| draw::apply(cad, &mut kernel.0, &plugin, &c, &d));
    JOB.with(|j| {
        if let Some(job) = j.borrow_mut().as_mut() {
            job.drawn = Some(r);
        }
    });
}

/// The values given to a command, kept for its next use; not what was picked.
fn remember(plugin: &Plugin, cmd: &PluginCommand, values: &serde_json::Map<String, serde_json::Value>) {
    let kept = values.iter().filter(|(k, _)| cmd.inputs.iter().any(|i| i.id == **k && !i.picked())).map(|(k, v)| (k.clone(), v.clone())).collect();
    GIVEN.with(|g| g.borrow_mut().insert((plugin.manifest.name.clone(), cmd.id.clone()), kept));
}

/// OK in the left panel, for a command that makes no feature: it runs.
fn finish_docked(plugin: &Plugin, cmd: &PluginCommand, values: serde_json::Map<String, serde_json::Value>, sent: serde_json::Map<String, serde_json::Value>) {
    remember(plugin, cmd, &values);
    let at = plugins().iter().position(|p| p.manifest.name == plugin.manifest.name).and_then(|p| plugin.manifest.commands.iter().position(|c| c.id == cmd.id).map(|c| (p, c)));
    if let Some((p, c)) = at {
        ASKED.with(|a| *a.borrow_mut() = Some((p, c, Some(sent))));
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
        Some((job.plugin.clone(), job.edits, edit))
    });
    let Some(((plugin, dir), edits, edit)) = pending else { return };
    // Not while the model is being built on another thread.
    if cad.lent || cad.loading.is_some() {
        return;
    }
    let r = if edits.any() {
        edit::apply(cad, &mut kernel.0, &edit::By::new(&plugin, &dir, edits), &edit, false).map(|n| edit::told(cad, n))
    } else {
        Err("It answered with changes to the model, which its plugin.json does not allow (\"edits\"). Nothing was changed.".into())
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
pub(crate) fn request(cad: &Cad, kernel: &mendy_kernel::Kernel, plugin: &Plugin, id: &str, format: Option<Format>, work: &Path, edits: Edits) -> Result<serde_json::Value, String> {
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
        "keep_dir": kept(plugin),
        "mendy_version": env!("CARGO_PKG_VERSION"),
        // For the names of what it makes: "en-US", "fr-FR"...
        "language": crate::lang::ALL[crate::prefs::get().language as usize % crate::lang::ALL.len()].1,
    });
    if edits.any() && !cad.home {
        request["model"] = mcp::model_state(cad);
        if cad.in_assembly() {
            request["model"]["components"] = edit::components(cad, &plugin.manifest.name);
        }
        request["data"] = edit::data(cad, &plugin.manifest.name).unwrap_or_default();
        request["features"] = edit::features(cad, &plugin.manifest.name);
        request["selection"] = cad.selection.iter().filter(|s| edit::kind(cad, s).is_some()).map(|s| edit::value(cad, s)).collect::<Vec<_>>().into();
    }
    Ok(request)
}

fn run(cad: &mut Cad, kernel: &KernelRes, plugin: &Plugin, cmd: &PluginCommand, inputs: Option<serde_json::Map<String, serde_json::Value>>) -> Result<(), String> {
    if busy() || crate::commands::wait_for_build(cad) {
        return Ok(());
    }
    if cad.sketch.is_some() || cad.pm.is_some() || cad.needs_rebuild || cad.asm.as_ref().is_some_and(|a| cad.in_assembly() && (a.busy() || a.in_motion())) {
        cad.set_status("Finish the current sketch or command first.");
        return Ok(());
    }
    if cmd.edits.any() && !cmd.edits.fits(cad) {
        cad.set_status(format!("{}: open {} in front first.", cmd.title, cmd.edits.what()));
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
    let run = start_asking(plugin, &request, &work, cmd.asks)?;
    JOB.with(|j| *j.borrow_mut() = Some(Job { title: cmd.title.clone(), run, work, making: None, plugin: (plugin.manifest.name.clone(), plugin.dir.clone()), edits: cmd.edits, edited: None, draws: cmd.draws.then(|| cmd.id.clone()), drawn: None, kind: JobKind::Command }));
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
                said.message = "Changing the model…".into();
            }
            Some(Err(e)) => said.done = Some(Err(e.clone())),
            Some(Ok(what)) => {
                if let Some(Ok(d)) = &mut said.done {
                    let what = what.clone();
                    d.message = if d.message.is_empty() || d.message == "Done." { what } else { format!("{}\n{what}", d.message) };
                }
            }
        }
    }
    // So are its sheets.
    let drawn = JOB.with(|j| j.borrow().as_ref().and_then(|j| j.drawn.clone()));
    let opened = |d: &Done| d.part.is_none() || making.as_ref().is_some_and(|m| matches!(m.2, Some(Ok(()))));
    if said.done.as_ref().is_some_and(|d| d.as_ref().is_ok_and(|d| d.drawing.is_some() && opened(d))) {
        match &drawn {
            None => {
                said.done = None;
                said.message = "Making the drawing…".into();
            }
            Some(Err(e)) => said.done = Some(Err(e.clone())),
            Some(Ok(what)) => {
                if let Some(Ok(d)) = &mut said.done {
                    d.message = if d.message.is_empty() || d.message == "Done." { what.clone() } else { format!("{}\n{what}", d.message) };
                }
            }
        }
    }
    // The change is seen in the model: no window to close.
    if let (true, Some(Ok(d))) = (matches!(edited, Some(Ok(_))) || matches!(drawn, Some(Ok(_))), &said.done) {
        if d.files.is_empty() && d.part.is_none() {
            JOB.with(|j| *j.borrow_mut() = None);
            let _ = std::fs::remove_dir_all(&work);
            cad.set_status(format!("{title}: {}", d.message.lines().next().unwrap_or("done")));
            return;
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
            // In line with what the groups below hold.
            None if docked_now() => {
                egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 10, top: 4, bottom: 6 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    rows(ui, dir, left, ("plugin_rows", n), items, values, picks);
                });
            }
            None => {
                rows(ui, dir, left, ("plugin_rows", n), items, values, picks);
            }
            // As the groups of Mendy's own PropertyManagers.
            Some(g) if docked_now() => {
                let paint = |ui: &egui::Ui, r: egui::Rect| {
                    draw_icon(ui, dir, &g.icon, r);
                };
                let show = picks.unfold > 0 && items.iter().any(|i| picks.active.as_ref() == Some(&i.id));
                if show {
                    crate::ui::unfold(ui.ctx(), &g.label);
                }
                crate::ui::group_first(ui, &g.label, (!g.icon.is_empty()).then_some(&paint as &dyn Fn(&egui::Ui, egui::Rect)), !g.closed, |ui| rows(ui, dir, left, ("plugin_rows", n), items, values, picks));
                if show {
                    picks.unfold -= 1;
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    ui.ctx().request_repaint();
                }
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
        let label_w = (label_w() - (ui.cursor().left() - left)).max(60.0);
        // Room for icons, unless it is scarce and there are none.
        let icons = !docked_now() || grid.iter().any(|i| !i.icon.is_empty());
        egui::Grid::new((salt, k)).num_columns(2).spacing([12.0, 6.0]).min_row_height(22.0).show(ui, |ui| {
            for i in grid.drain(..) {
                let l = ui.horizontal(|ui| {
                    ui.set_width(label_w);
                    // The space of an icon even without one, so the labels line up.
                    if icons {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                        draw_icon(ui, dir, &i.icon, r);
                    }
                    ui.add(egui::Label::new(&i.label).wrap())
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
        } else if i.kind == "points" {
            flush(ui, &mut grid, values, k);
            points_box(ui, dir, i, picks);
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
        ui.set_width(label_w() + field_w());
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

/// A box of points: each with its coordinates to type, light blue while the
/// window's clicks go to it.
fn points_box(ui: &mut egui::Ui, dir: &Path, i: &Input, picks: &mut Picks) {
    let mut spots = picks.points.get(&i.id).cloned().unwrap_or_default();
    let was = spots.clone();
    let active = picks.active.as_ref() == Some(&i.id);
    let l = ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        if !draw_icon(ui, dir, &i.icon, r) {
            crate::icons::paint(ui.painter(), r, crate::icons::Icon::Point, true);
        }
        ui.label(&i.label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !spots.is_empty() && ui.small_button("Clear").on_hover_text("Take them all out").clicked() {
                spots.clear();
            }
            if i.max.is_none_or(|m| (spots.len() as f64) < m) && ui.small_button("Add").on_hover_text("Another point, 100 mm on: then type where it is").clicked() {
                let on = match spots.as_slice() {
                    [.., a, b] => (b.at - a.at).try_normalize(),
                    [a] => a.direction,
                    [] => None,
                };
                let from = spots.last().map(|s| s.at);
                spots.push(points::Spot::free(from.map_or(bevy::math::DVec3::ZERO, |p| p + on.unwrap_or(bevy::math::DVec3::X) * 100.0)));
            }
        });
    });
    if !i.about.is_empty() {
        l.response.on_hover_text(&i.about);
    }
    let fill = if active { egui::Color32::from_rgb(214, 234, 252) } else { ui.visuals().extreme_bg_color };
    let stroke = if active { egui::Stroke::new(1.5, crate::ui::ACCENT) } else { egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color) };
    let mut gone = None;
    let r = egui::Frame::new().fill(fill).stroke(stroke).corner_radius(3.0).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
        ui.set_width(label_w() + field_w());
        ui.set_min_height(44.0);
        if spots.is_empty() || active && spots.len() < 2 && i.path {
            ui.label(egui::RichText::new(if active { "Click points in the window: rims, corners, faces, or in the open" } else { "Click here, then click points" }).weak().italics());
        }
        egui::ScrollArea::vertical().id_salt(("plugin_points", &i.id)).max_height(150.0).show(ui, |ui| {
            // At the left the three just fit.
            let (gap, places) = if docked_now() { (3.0, 1) } else { (6.0, 3) };
            if docked_now() {
                ui.spacing_mut().button_padding.x = 2.0;
                ui.spacing_mut().interact_size.x = 30.0;
            }
            egui::Grid::new(("plugin_points_rows", &i.id)).num_columns(6).spacing([gap, 3.0]).show(ui, |ui| {
                for (n, s) in spots.iter_mut().enumerate() {
                    ui.label(egui::RichText::new(format!("{}", n + 1)).weak());
                    let mut typed = false;
                    for (name, x) in [("X", &mut s.at.x), ("Y", &mut s.at.y), ("Z", &mut s.at.z)] {
                        typed |= ui.add(egui::DragValue::new(x).prefix(format!("{name} ")).speed(1.0).max_decimals(places)).changed();
                    }
                    // No longer on what was clicked.
                    if typed {
                        *s = points::Spot::free(s.at);
                    }
                    if !docked_now() {
                        ui.label(egui::RichText::new(if s.kind == "free" { "" } else { s.kind }).weak().size(11.0));
                    }
                    if ui.small_button("×").on_hover_text("Take it out").clicked() {
                        gone = Some(n);
                    }
                    ui.end_row();
                }
            });
        });
    });
    if let Some(n) = gone {
        spots.remove(n);
    }
    if spots != was {
        picks.typed = Some((i.id.clone(), spots));
    }
    if !active {
        let r = ui.interact(r.response.rect, ui.id().with(("plugin_points", &i.id)), egui::Sense::click());
        if r.clicked() {
            picks.clicked = Some(i.id.clone());
        }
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
    // Three across in the panel at the left.
    let small = docked_now();
    let (size, side) = if small { (egui::vec2(((label_w() + field_w()) / 3.0 - 4.0).max(60.0), 66.0), 32.0) } else { (egui::vec2(104.0, 96.0), 64.0) };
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
            let pic = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 6.0 + side / 2.0), egui::vec2(side, side));
            if let Some(name) = i.option_icons.get(o) {
                draw_icon(ui, dir, name, pic);
            }
            let ink = if on { vis.strong_text_color() } else { vis.text_color() };
            // (Two lines at most, as wide as the card.)
            let mut job = egui::text::LayoutJob::simple(o.clone(), egui::FontId::proportional(if small { 10.0 } else { 12.0 }), ink, r.width() - 4.0);
            job.halign = egui::Align::Center;
            job.wrap.max_rows = 2;
            let text = ui.painter().layout_job(job);
            let mid = (r.top() + 6.0 + side + r.bottom()) / 2.0;
            ui.painter().galley(egui::pos2(r.center().x, mid - text.size().y / 2.0), text, ink);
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

thread_local! {
    /// The two of them while the fields are drawn in the left panel.
    static WIDTHS: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) };
}

fn docked_width(w: Option<f32>) {
    WIDTHS.set(w.map(|w| {
        let w = (w - 34.0).clamp(150.0, 420.0);
        ((w * 0.44).min(LABEL_W), w - (w * 0.44).min(LABEL_W))
    }));
}

fn docked_now() -> bool {
    WIDTHS.get().is_some()
}

fn label_w() -> f32 {
    WIDTHS.get().map_or(LABEL_W, |w| w.0)
}

fn field_w() -> f32 {
    WIDTHS.get().map_or(FIELD_W, |w| w.1)
}

/// The value of one input.
fn field(ui: &mut egui::Ui, i: &Input, values: &mut serde_json::Map<String, serde_json::Value>) -> egui::Response {
    let v = values.entry(i.id.clone()).or_insert_with(|| i.first());
    let (lo, hi) = (i.min.unwrap_or(f64::MIN), i.max.unwrap_or(f64::MAX));
    let unit = if i.unit.is_empty() { String::new() } else { format!(" {}", i.unit) };
    match i.kind.as_str() {
        "choice" => {
            let mut now = v.as_str().unwrap_or_default().to_string();
            let r = egui::ComboBox::from_id_salt(("plugin_input", &i.id)).selected_text(&now).width(field_w()).show_ui(ui, |ui| {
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
            let r = ui.add_sized([field_w(), 20.0], egui::DragValue::new(&mut n).range(lo.max(-1e15) as i64..=hi.min(1e15) as i64).speed(0.2).suffix(unit));
            *v = n.into();
            r
        }
        "text" => {
            let mut t = v.as_str().unwrap_or_default().to_string();
            let r = ui.add(egui::TextEdit::singleline(&mut t).id_salt(("plugin_text", &i.id)).desired_width(field_w()));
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
                ui.set_width(field_w());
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
                if !now.is_empty() && ui.small_button("×").on_hover_text("None").clicked() {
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
                ui.spacing_mut().slider_width = field_w() - box_w - ui.spacing().item_spacing.x;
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
            let r = ui.add_sized([field_w(), 20.0], egui::DragValue::new(&mut n).range(lo..=hi).speed(i.step.unwrap_or(0.1)).max_decimals(4).suffix(unit));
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

    #[test]
    fn a_plugin_may_need_a_newer_mendy() {
        assert!(too_new("0.21", "0.20.2") && too_new("0.20.3", "0.20.2") && too_new("1", "0.99.9"));
        assert!(!too_new("", "0.20.2") && !too_new("0.20", "0.20.2") && !too_new("0.20.2", "0.20.2"));
        let read = |v: serde_json::Value| serde_json::from_value::<Edits>(v);
        assert_eq!(read(serde_json::json!(true)).unwrap(), Edits { part: true, assembly: false });
        assert_eq!(read(serde_json::json!("assembly")).unwrap(), Edits { part: false, assembly: true });
        assert_eq!(read(serde_json::json!(["part", "assembly"])).unwrap(), Edits { part: true, assembly: true });
        assert!(read(serde_json::json!("drawing")).is_err());
    }

    /// The Pipe Run example, as Mendy runs it: pipes between two ports, that
    /// follow when one is moved; its question answered; its list shown.
    #[cfg(unix)]
    #[test]
    fn the_pipe_run_example_works() {
        use bevy::math::DVec3;
        if Command::new("python3").arg("--version").output().is_err() {
            eprintln!("no python3: skipped");
            return;
        }
        let (found, _) = read_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins"));
        let kit = found.into_iter().find(|p| p.manifest.name == "Pipe Run").unwrap();
        let edits = Edits { part: false, assembly: true };
        let by = edit::By::new("Pipe Run", &kit.dir, edits);
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = mendy_kernel::Kernel::new();
        crate::assembly::start_new(&mut cad);
        // Two pumps, each with a port on top.
        let pump = |tag: &str, x: f64| serde_json::json!({"tool": "make_component", "args": {"tag": tag, "name": "Pump", "position": [x, 0, 0], "steps": [
            {"tool": "box", "args": {"corner": [-100, -100, 0], "size": [200, 200, 100]}},
            {"tool": "cylinder", "args": {"base": [0, 0, 100], "diameter": 60, "height": 50}}]}});
        let others = edit::By::new("Pumps", &kit.dir, edits);
        edit::apply(&mut cad, &mut k, &others, &serde_json::json!({"steps": [pump("a", 0.0), pump("b", 1000.0)]}), false).unwrap();
        let count = |cad: &Cad| cad.asm.as_ref().unwrap().a.comps.len();
        assert_eq!((count(&cad), cad.asm.as_ref().unwrap().a.parts.len()), (2, 1), "made alike, they share a part");
        // In another color as well: that is the component's own. The user's
        // color stays until the plugin gives another.
        let look = |cad: &Cad| cad.asm.as_ref().unwrap().a.comps.iter().map(|c| c.look.as_ref().map(|l| l.color)).collect::<Vec<_>>();
        for (given, mine, want) in [(Some([1.0, 0.0, 0.0f32]), None, Some([1.0, 0.0, 0.0f32])), (Some([1.0, 0.0, 0.0]), Some([0.0, 0.0, 1.0f32]), Some([0.0, 0.0, 1.0])), (None, None, None)] {
            if let Some(m) = mine {
                cad.asm.as_mut().unwrap().a.comps[1].look = Some(Box::new(crate::looks::plain(m)));
            }
            let mut b = pump("b", 1000.0);
            b["args"]["color"] = serde_json::json!(given);
            edit::apply(&mut cad, &mut k, &others, &serde_json::json!({"steps": [pump("a", 0.0), b]}), false).unwrap();
            assert_eq!((look(&cad), cad.asm.as_ref().unwrap().a.parts.len()), (vec![None, want], 1));
        }
        let undo = cad.asm.as_ref().unwrap().undo_len();
        // The ports are known by their middles.
        let at: Vec<serde_json::Value> = [[0.0, 0.0, 150.0], [0.0, 0.0, 400.0], [1000.0, 0.0, 400.0], [1000.0, 0.0, 150.0]].iter().map(|p| points::known(&cad, DVec3::from_array(*p)).value(&cad)).collect();
        assert_eq!((at[0]["kind"].as_str(), at[1]["kind"].as_str(), at[3]["component"].as_str()), (Some("center"), Some("free"), Some("Pump<2>")), "{at:?}");
        assert_eq!(at[3]["on"]["point"], serde_json::json!([0.0, 0.0, 150.0]));
        let ask = |cad: &mut Cad, k: &mut mendy_kernel::Kernel, id: &str, more: serde_json::Value| -> Done {
            let work = work_dir().unwrap();
            let mut r = request(cad, k, &kit, id, None, &work, edits).unwrap();
            for (key, v) in more.as_object().unwrap() {
                r[key] = v.clone();
            }
            let run = start_asking(&kit, &r, &work, id == "check").unwrap();
            let begin = std::time::Instant::now();
            while run.said().done.is_none() {
                assert!(begin.elapsed().as_secs() < 30, "no answer");
                run.pump(cad, k);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let s = run.said();
            s.done.unwrap().unwrap_or_else(|e| panic!("{id}: {e} {:?}", s.log))
        };
        // Its PropertyManager: the pipes are there while it is open, and
        // are one step to undo once it is closed with OK.
        have(&kit);
        let mut k = KernelRes(k, Default::default());
        let cmd = kit.manifest.commands[0].clone();
        assert!(feature::docked(&cmd) && cmd.is_feature() && own_tabs(&cad).contains(&"Piping".to_string()));
        let given = |v: serde_json::Value| Some(v.as_object().unwrap().clone());
        let start_with = serde_json::json!({"points": at, "size": "DN40", "bend": "Long (1.5 D)"});
        feature::begin(&mut cad, &kit, &cmd, given(start_with.clone()), None, None);
        assert!(feature::open() && cad.asm.as_ref().unwrap().busy());
        until(&mut cad, &mut k, |cad| count(cad) == 7);
        // Cancel: as it was.
        feature::answer(false);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!((count(&cad), cad.asm.as_ref().unwrap().undo_len()), (2, undo));
        assert!(cad.asm.as_ref().unwrap().a.plugin_features.is_empty());
        feature::begin(&mut cad, &kit, &cmd, given(start_with), None, None);
        until(&mut cad, &mut k, |cad| count(cad) == 7);
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!((count(&cad), cad.asm.as_ref().unwrap().undo_len()), (7, undo + 1));
        let f = |cad: &Cad| cad.asm.as_ref().unwrap().a.plugin_features[0].clone();
        assert_eq!((f(&cad).name.as_str(), f(&cad).inputs["size"].as_str()), ("Pipe Run1", Some("DN40")));
        // As long, and as big, as worked out by hand; and end to end.
        let (r, od, id) = (72.45, 48.3, 41.9f64);
        let length = 2.0 * (250.0 - r) + 1000.0 - 2.0 * r + 2.0 * r * std::f64::consts::FRAC_PI_2;
        let want = (od * od - id * id) * std::f64::consts::FRAC_PI_4 * length;
        let pipes = |cad: &Cad| -> (f64, DVec3, DVec3) {
            let a = cad.asm.as_ref().unwrap();
            let own: Vec<usize> = a.a.made_by_plugin(f(cad).id).into_iter().flat_map(|c| a.bodies_of(c)).collect();
            let pts: Vec<DVec3> = cad.out.edges.iter().filter(|e| own.contains(&e.solid)).flat_map(|e| e.fine.clone()).collect();
            let (lo, hi) = pts.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
            (own.iter().map(|b| cad.out.bodies[*b].volume).sum(), lo, hi)
        };
        let (volume, lo, hi) = pipes(&cad);
        assert!((volume - want).abs() < 1e-3 * want, "{volume} for {want}");
        assert!((lo.z - 150.0).abs() < 1e-3 && (hi.z - 424.15).abs() < 0.2 && (hi.x - 1024.15).abs() < 0.2 && (lo.x + 24.15).abs() < 0.2, "{lo} {hi}");
        // Its question about the model is answered: nothing overlaps.
        let d = ask(&mut cad, &mut k.0, "check", serde_json::json!({}));
        assert!(d.message.contains("No pipe"), "{}", d.message);
        // The second pump moved up and away: the pipes go along, in the same step.
        let b = cad.asm.as_ref().unwrap().a.comps[1].id;
        let names = |cad: &Cad| { let a = cad.asm.as_ref().unwrap(); a.a.comps.iter().map(|c| a.a.comp_name(c.id)).collect::<Vec<_>>() };
        let before = names(&cad);
        crate::assembly::place(&mut cad, b, Some(DVec3::new(1200.0, 0.0, 50.0)), None, None, None, None);
        crate::commands::rebuild(&mut cad, &mut k.0);
        let steps_now = cad.asm.as_ref().unwrap().undo_len();
        until(&mut cad, &mut k, |cad| f(cad).inputs["points"][3]["point"][0] == 1200.0);
        assert_eq!((count(&cad), cad.asm.as_ref().unwrap().undo_len()), (7, steps_now));
        let (longer, _, hi) = pipes(&cad);
        assert!((longer - volume - (od * od - id * id) * std::f64::consts::FRAC_PI_4 * 150.0).abs() < 1e-3 * want, "{volume} -> {longer}");
        assert!((hi.x - 1224.15).abs() < 0.2 && (hi.z - 424.15).abs() < 0.2, "{hi}");
        // Only the two pipes whose length changed are other parts.
        assert_eq!(names(&cad).iter().zip(&before).filter(|(a, b)| a != b).count(), 2, "{before:?} {:?}", names(&cad));
        // Edited: another size; every piece is another, and there are as many.
        feature::ask_edit(f(&cad).id);
        until(&mut cad, &mut k, |_| feature::open());
        feature::set_for_tests("size", "DN50".into());
        until(&mut cad, &mut k, |cad| f(cad).inputs["size"] == "DN50");
        // What it cannot make is said, and the last that could be stays.
        let tight = f(&cad).inputs["points"].clone();
        let mut short = tight.clone();
        short[1]["point"] = serde_json::json!([0.0, 0.0, 160.0]);
        feature::set_for_tests("points", short);
        until(&mut cad, &mut k, |_| feature::error_for_tests().is_some_and(|e| e.contains("too near")));
        assert_eq!(count(&cad), 7);
        feature::set_for_tests("points", tight);
        until(&mut cad, &mut k, |_| feature::error_for_tests().is_none());
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!((count(&cad), cad.asm.as_ref().unwrap().undo_len()), (7, steps_now + 1));
        assert!(names(&cad)[2..].iter().all(|n| n.contains("DN50")), "{:?}", names(&cad));
        assert!(cad.asm.as_mut().unwrap().step(true));
        assert!(names(&cad)[2..].iter().all(|n| n.contains("DN40")));
        crate::commands::rebuild(&mut cad, &mut k.0);
        let d = ask(&mut cad, &mut k.0, "list", serde_json::json!({"panel": {"id": "list", "event": {"type": "open"}, "values": {}}}));
        assert_eq!(d.panel.unwrap()["items"][1]["rows"][3], serde_json::json!(["total", 1360.2]));
        // Kept in the file, tags and feature.
        let a = mendy_document::assembly::Assembly::from_json(&cad.asm.as_ref().unwrap().a.to_json()).unwrap();
        assert_eq!(a, cad.asm.as_ref().unwrap().a);
        assert!(a.tagged("Pipe Run", Some(f(&cad).id), "elbow1").is_some());
        // A step that fails leaves everything as it was; the pumps are not its own.
        let was = cad.asm.as_ref().unwrap().a.clone();
        let inputs = f(&cad).inputs.as_object().unwrap().clone();
        let again = edit::Want { id: Some(f(&cad).id), command: "run", base: "Pipe Run", inputs: &inputs };
        for (component, why) in [("#pipe9", "no component with the tag"), ("Pump<1>", "only the components it made")] {
            let e = edit::apply_feature(&mut cad, &mut k.0, &by, &serde_json::json!({"steps": [{"tool": "clear_components"}, {"tool": "move_component", "args": {"component": component, "position": [0, 0, 0]}}]}), &again, false).unwrap_err();
            assert!(e.contains(why) && e.contains("Nothing was changed"), "{e}");
            assert_eq!(cad.asm.as_ref().unwrap().a, was);
        }
        // Suppressed, renamed and deleted from the tree; and by the AI.
        let id = f(&cad).id;
        feature::suppress(&mut cad, id);
        assert_eq!(cad.asm.as_ref().unwrap().a.comps.iter().filter(|c| c.suppressed).count(), 5);
        feature::suppress(&mut cad, id);
        feature::rename(&mut cad, id, "Cooling").unwrap();
        crate::commands::rebuild(&mut cad, &mut k.0);
        let r = crate::mcp::perform(&mut cad, &mut k.0, "get_state", &serde_json::json!({})).to_string();
        assert!(r.contains("Cooling") && r.contains("plugin_pipe_run_run"), "{r}");
        let r = crate::mcp::perform(&mut cad, &mut k.0, "plugin_feature", &serde_json::json!({"name": "cooling", "action": "delete"}));
        assert!(r.get("isError").is_none(), "{r}");
        assert_eq!(count(&cad), 2);
        assert!(cad.asm.as_ref().unwrap().a.plugin_features.is_empty());
    }

    /// Parts with ports: a valve and a flange from the library put on them,
    /// a pipe from port to port, and all of it going along with the pump.
    #[cfg(unix)]
    #[test]
    fn library_parts_go_on_ports() {
        use bevy::math::DVec3;
        if Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let (found, bad) = read_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins"));
        assert!(bad.is_empty(), "{bad:?}");
        let kit = found.into_iter().find(|p| p.manifest.name == "Pipe Run").unwrap();
        have(&kit);
        assert_eq!(library::check(&kit.manifest), None);
        let edits = Edits { part: false, assembly: true };
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = KernelRes(mendy_kernel::Kernel::new(), Default::default());
        crate::assembly::start_new(&mut cad);
        let others = edit::By::new("Pumps", &kit.dir, edits);
        let pump = serde_json::json!({"tool": "make_component", "args": {"tag": "a", "name": "Pump", "position": [0, 0, 0],
            "steps": [{"tool": "box", "args": {"corner": [-100, -100, 0], "size": [200, 200, 150]}}],
            "ports": [{"name": "outlet", "at": [0, 0, 150], "direction": [0, 0, 2], "size": "DN50", "kind": "pipe"}]}});
        edit::apply(&mut cad, &mut k.0, &others, &serde_json::json!({"steps": [pump.clone()]}), false).unwrap();
        crate::commands::rebuild(&mut cad, &mut k.0);
        // MENDY_PIPE_SAVE: a file with two pumps, to try the plugin on.
        if let Ok(file) = std::env::var("MENDY_PIPE_SAVE") {
            let mut two = pump.clone();
            (two["args"]["tag"], two["args"]["position"]) = ("b".into(), serde_json::json!([900, 0, 0]));
            edit::apply(&mut cad, &mut k.0, &others, &serde_json::json!({"steps": [two]}), false).unwrap();
            std::fs::write(file, cad.asm.as_ref().unwrap().a.to_json()).unwrap();
            return;
        }
        let names = |cad: &Cad| { let a = &cad.asm.as_ref().unwrap().a; a.comps.iter().map(|c| a.comp_name(c.id)).collect::<Vec<_>>() };
        let port = |cad: &Cad, comp: &str, port: &str| -> mendy_document::plugin::Port {
            let a = &cad.asm.as_ref().unwrap().a;
            let c = a.comps.iter().find(|c| a.comp_name(c.id).starts_with(comp)).unwrap_or_else(|| panic!("no {comp} in {:?}", names(cad)));
            edit::ports(a, c).into_iter().find(|p| p.name == port).unwrap()
        };
        let ai = |cad: &mut Cad, k: &mut KernelRes, tool: &str, args: serde_json::Value| -> String {
            let r = crate::mcp::perform(cad, &mut k.0, tool, &args);
            assert!(r.get("isError").is_none(), "{tool}: {r}");
            r["content"][0]["text"].as_str().unwrap_or_default().to_string()
        };
        // The AI finds the ports, the library and how to use them.
        assert!(ai(&mut cad, &mut k, "get_state", serde_json::json!({})).contains("outlet"));
        assert!(ai(&mut cad, &mut k, "library_items", serde_json::json!({})).contains("gate-valve-dn40"));
        assert!(crate::mcp::skills::answer(Some("plugin-piping"), None).unwrap().contains("set_ports"));
        // On a port: its size, facing it.
        ai(&mut cad, &mut k, "library_items", serde_json::json!({"item": "gate-valve-dn40", "at": {"component": "Pump<1>", "port": "outlet"}}));
        assert!(names(&cad)[1].contains("Gate Valve DN50"), "{:?}", names(&cad));
        let (inn, out) = (port(&cad, "Gate Valve", "in"), port(&cad, "Gate Valve", "out"));
        assert!(DVec3::from_array(inn.at).distance(DVec3::new(0.0, 0.0, 150.0)) < 1e-6 && DVec3::from_array(inn.direction).distance(-DVec3::Z) < 1e-9, "{inn:?}");
        assert!(DVec3::from_array(out.at).distance(DVec3::new(0.0, 0.0, 300.0)) < 1e-6, "{out:?}");
        let valve = names(&cad)[1].clone();
        ai(&mut cad, &mut k, "library_items", serde_json::json!({"item": "plate-flange-dn50", "at": {"component": valve, "port": "out"}}));
        assert_eq!(port(&cad, "Flange", "out").at[2], 318.0);
        // The pipe starts at the flange's port.
        let from = points::known(&cad, DVec3::new(0.0, 0.0, 318.0)).value(&cad);
        assert_eq!((from["port"]["name"].as_str(), from["port"]["size"].as_str()), (Some("out"), Some("DN50")), "{from}");
        let cmd = kit.manifest.commands[0].clone();
        let to = |p: [f64; 3]| points::known(&Cad::default(), DVec3::from_array(p));
        let path = serde_json::json!([from, to([0.0, 0.0, 700.0]).value(&cad), to([900.0, 0.0, 700.0]).value(&cad)]);
        feature::begin(&mut cad, &kit, &cmd, serde_json::json!({"points": path, "size": "DN50", "bend": "Long (1.5 D)"}).as_object().cloned(), None, None);
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!(names(&cad).len(), 6, "{:?} {}", names(&cad), cad.status);
        // The pump turned over and moved: valve, flange and pipe follow, one after the other.
        let id = cad.asm.as_ref().unwrap().a.comps[0].id;
        crate::assembly::place(&mut cad, id, Some(DVec3::new(50.0, 0.0, 20.0)), None, None, None, None);
        crate::commands::rebuild(&mut cad, &mut k.0);
        until(&mut cad, &mut k, |cad| cad.asm.as_ref().unwrap().a.plugin_features[2].inputs["points"][0]["point"][2] == 338.0);
        let at = |p: mendy_document::plugin::Port| DVec3::from_array(p.at);
        assert!(at(port(&cad, "Gate Valve", "out")).distance(DVec3::new(50.0, 0.0, 320.0)) < 1e-6);
        assert!(at(port(&cad, "Flange", "out")).distance(DVec3::new(50.0, 0.0, 338.0)) < 1e-6);
        // The panel tells of runs and fittings.
        let work = work_dir().unwrap();
        let mut r = request(&cad, &k.0, &kit, "list", None, &work, edits).unwrap();
        r["panel"] = serde_json::json!({"id": "list", "event": {"type": "open"}, "values": {}});
        let run = start_asking(&kit, &r, &work, false).unwrap();
        let said = wait(&run);
        assert!(said.done.unwrap().unwrap().panel.unwrap().to_string().contains("Gate valve"));
        // A part file in a plugin's folder, with ports set by the AI: put
        // against the port it is dropped on.
        let dir = work_dir().unwrap();
        let mut part = Cad { home: false, ..Cad::default() };
        let mut pk = KernelRes(mendy_kernel::Kernel::new(), Default::default());
        ai(&mut part, &mut pk, "box", serde_json::json!({"corner": [0, -10, -10], "size": [30, 20, 20]}));
        ai(&mut part, &mut pk, "set_ports", serde_json::json!({"ports": [{"name": "in", "at": [30, 0, 0], "direction": [1, 0, 0]}]}));
        std::fs::write(dir.join("stub.mcpart"), part.doc.to_json()).unwrap();
        let mut own = kit.clone();
        own.dir = dir.clone();
        let item: library::Item = serde_json::from_value(serde_json::json!({"id": "stub", "label": "Stub", "part": "stub.mcpart"})).unwrap();
        let spot = points::known(&cad, DVec3::new(50.0, 0.0, 170.0));
        assert_eq!(spot.direction, Some(DVec3::Z));
        let name = library::put(&mut cad, &mut k.0, &own, &item, &spot).unwrap();
        let put = port(&cad, &name, "in");
        assert!(DVec3::from_array(put.at).distance(spot.at) < 1e-6 && DVec3::from_array(put.direction).distance(-DVec3::Z) < 1e-9, "{put:?}");
        let _ = std::fs::remove_dir_all(&dir);
        // Items that cannot be used are told.
        let mut m = kit.manifest.clone();
        m.library.as_mut().unwrap().items[0].command = "nothing".into();
        assert!(library::check(&m).unwrap().contains("no command nothing"));
    }

    /// A plugin found, as when its folder is read.
    #[cfg(unix)]
    fn have(p: &Plugin) {
        with_found(|_| ());
        let mut f = FOUND.lock().unwrap_or_else(|e| e.into_inner());
        if !f.plugins.iter().any(|q| q.manifest.name == p.manifest.name) {
            f.plugins.push(p.clone());
        }
    }

    /// How long headers with many saddle clamps take, one after the other.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn routing_headers_in_time() {
        let Ok(dir) = std::env::var("MENDY_ROUTING") else { return };
        let (found, _) = read_folder(Path::new(&dir));
        let r = found.into_iter().find(|p| p.manifest.name == "Routing").unwrap();
        have(&r);
        let mut cad = Cad { home: false, ..Cad::default() };
        crate::assembly::start_new(&mut cad);
        let mut k = KernelRes(mendy_kernel::Kernel::new(), Default::default());
        let route = r.manifest.commands.iter().find(|c| c.id == "route").unwrap().clone();
        for n in 0..4 {
            let z = n as f64 * 4000.0;
            let clamps: Vec<_> = (0..29).map(|i| serde_json::json!([1200.0 + i as f64 * 1800.0, 0, z])).collect();
            let color = ["#ff0000", "#00ff00", "#0000ff", "#ffff00"][n];
            let args = serde_json::json!({"points": [[0, 0, z], [54000, 0, z]], "auto": false, "standard": "PVC-U, PN10", "glued_size": "d110", "saddles": clamps, "glued_saddle": "d50", "stock": 6000, "paint": true, "color": color});
            let t = std::time::Instant::now();
            let said = tools::run(&mut cad, &mut k.0, &r, &route, &args).unwrap_or_else(|e| panic!("{e}"));
            let made = t.elapsed();
            crate::commands::rebuild(&mut cad, &mut k.0);
            let a = &cad.asm.as_ref().unwrap().a;
            println!("header {n}: {} ms + rebuild {} ms, {} components of {} parts", made.as_millis(), (t.elapsed() - made).as_millis(), a.comps.len(), a.parts.len());
            // (With MENDY_PROFILE=1.)
            print!("{}", mendy_kernel::prof::report());
            assert!(said.get("isError").is_none(), "{said}");
        }
    }

    /// The Routing plugin, from the folder MENDY_ROUTING has its folder in:
    /// everything in its library is sound, and pump, tank and what goes
    /// between them do not run into each other. MENDY_ROUTING_SAVE writes it.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn routing_from_its_folder() {
        use bevy::math::DVec3;
        let Ok(dir) = std::env::var("MENDY_ROUTING") else { return };
        let (found, bad) = read_folder(Path::new(&dir));
        assert!(bad.is_empty(), "{bad:?}");
        let r = found.into_iter().find(|p| p.manifest.name == "Routing").unwrap();
        have(&r);
        assert_eq!(library::check(&r.manifest), None);
        let new = || {
            let mut cad = Cad { home: false, ..Cad::default() };
            crate::assembly::start_new(&mut cad);
            (cad, KernelRes(mendy_kernel::Kernel::new(), Default::default()))
        };
        let command = |id: &str| r.manifest.commands.iter().find(|c| c.id == id).unwrap().clone();
        let run = |cad: &mut Cad, k: &mut KernelRes, id: &str, args: serde_json::Value| -> String {
            let said = tools::run(cad, &mut k.0, &r, &command(id), &args).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
            assert!(said.get("isError").is_none(), "{id} {args}: {said}");
            crate::commands::rebuild(cad, &mut k.0);
            assert!(cad.out.errors.is_empty(), "{id} {args}: {:?}", cad.out.errors);
            said["content"][0]["text"].as_str().unwrap_or_default().to_string()
        };
        // One of each kind, small and large, in both standards.
        let (mut cad, mut k) = new();
        let (mut x, mut parts) = (0.0, 0);
        for i in r.manifest.library.as_ref().unwrap().items.iter().filter(|i| ["DN25", "DN100"].iter().any(|s| i.label.contains(s)) || i.group == "Equipment") {
            for std in ["ISO, PN16", "ASME Sch 40"] {
                let mut args = serde_json::to_value(&i.inputs).unwrap();
                (args["at"], args["standard"]) = (serde_json::json!([[x, 0, 0]]), std.into());
                run(&mut cad, &mut k, &i.command, args);
                (x, parts) = (x + 3000.0, parts + 1);
            }
        }
        for i in r.manifest.library.as_ref().unwrap().items.iter().filter(|i| i.group.starts_with("PVC") && ["d20", "d63", "d110"].iter().any(|d| i.inputs["glued_size"] == *d)) {
            let mut args = serde_json::to_value(&i.inputs).unwrap();
            args["at"] = serde_json::json!([[x, 0, 0]]);
            run(&mut cad, &mut k, &i.command, args);
            (x, parts) = (x + 3000.0, parts + 1);
        }
        // Only the shapes of some of them (for working on one).
        let only = std::env::var("MENDY_ROUTING_ONLY").ok();
        println!("{parts} parts, {} components", cad.asm.as_ref().unwrap().a.comps.len());
        let a = cad.asm.as_ref().unwrap();
        for p in a.a.parts.iter().filter(|p| only.as_ref().is_none_or(|o| p.doc.name.contains(o))) {
            let mut own = mendy_kernel::Kernel::new();
            let t = std::time::Instant::now();
            let out = own.rebuild(&p.doc, None);
            println!("{:>6} ms  {}", t.elapsed().as_millis(), p.doc.name);
            // What is fastened on, as nuts and a handwheel, is a body of its own.
            let several = ["Bolt set", "Pump", "Tank", "Gate valve", "Ball valve", "Check valve"].iter().any(|n| p.doc.name.starts_with(n));
            let one = if several { out.solid_count > 3 } else { out.solid_count == 1 };
            // A collar and the loose flange behind it; a valve and its handle.
            let one = if ["Flange adapter", "Union ball valve"].iter().any(|n| p.doc.name.starts_with(n)) { out.solid_count == 2 } else { one };
            assert!(out.errors.is_empty() && one && out.volume > 100.0, "{}: {:?} {} bodies {}", p.doc.name, out.errors, out.solid_count, out.volume);
        }
        if let Ok(f) = std::env::var("MENDY_ROUTING_SAVE") {
            std::fs::write(f.replace(".mcasm", " parts.mcasm"), a.a.to_json()).unwrap();
        }
        if only.is_some() {
            return;
        }
        // Pump, tank, and routes with a valve and a tee.
        let (mut cad, mut k) = new();
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Pump", "size": "DN50 (2 in)", "at": [[0, 0, 0]]}));
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Tank", "size": "DN65 (2 1/2 in)", "at": [[1900, 0, 700]], "turn": 180}));
        let port = |cad: &Cad, comp: &str, port: &str| {
            let a = &cad.asm.as_ref().unwrap().a;
            let c = a.comps.iter().rfind(|c| a.comp_name(c.id).starts_with(comp)).unwrap();
            edit::ports(a, c).into_iter().find(|p| p.name == port).unwrap_or_else(|| panic!("{comp} has no {port}")).at
        };
        let (from, to) = (port(&cad, "Pump", "discharge"), port(&cad, "Tank", "inlet"));
        let said = run(&mut cad, &mut k, "route", serde_json::json!({"points": [from, to], "size": "As the port"}));
        println!("{said}");
        let valve = [from[0], from[1] + 350.0, from[2]];
        let said = run(&mut cad, &mut k, "route", serde_json::json!({"feature": "Route1", "valves": [valve], "stub": 900, "tees": [[from[0], from[1] + 700.0, from[2]]], "branch_turn": 180}));
        println!("{said}");
        let branch = port(&cad, "Tee", "branch");
        let said = run(&mut cad, &mut k, "route", serde_json::json!({"points": [branch, [branch[0] - 500.0, branch[1] + 400.0, branch[2] - 300.0]]}));
        println!("{said}");
        let free = port(&cad, "Pipe", "end");
        run(&mut cad, &mut k, "fitting", serde_json::json!({"at": [free], "type": "Ball valve"}));
        let low = [port(&cad, "Pump", "suction"), port(&cad, "Tank", "outlet")];
        let said = run(&mut cad, &mut k, "route", serde_json::json!({"points": low}));
        println!("{said}");
        let said = run(&mut cad, &mut k, "check", serde_json::json!({}));
        println!("{said}");
        assert!(said.contains("No pipe or fitting runs into anything"), "{said}");
        // The pump moved: all of it is where it was joined.
        if let Ok(f) = std::env::var("MENDY_ROUTING_SAVE") {
            std::fs::write(f, cad.asm.as_ref().unwrap().a.to_json()).unwrap();
        }
        let id = cad.asm.as_ref().unwrap().a.comps[0].id;
        let up = port(&cad, "Pump", "suction")[1];
        // How far the valve and the tee of Route1 are from the pump, and where
        // the points of them are.
        let beside = |cad: &Cad| -> Vec<DVec3> {
            let a = &cad.asm.as_ref().unwrap().a;
            let pump = DVec3::from(port(cad, "Pump", "discharge"));
            let f = a.plugin_features.iter().find(|f| f.name == "Route1").unwrap();
            let made = a.comps.iter().filter(|c| c.tag.as_ref().is_some_and(|t| t.feature == Some(f.id) && ["valve1", "tee1"].contains(&t.tag.as_str())));
            let mut all: Vec<DVec3> = made.map(|c| c.pose.point(DVec3::ZERO) - pump).collect();
            assert_eq!(all.len(), 2);
            for k in ["valves", "tees"] {
                all.push(serde_json::from_value::<DVec3>(f.inputs[k][0]["point"].clone()).unwrap() - pump);
            }
            all
        };
        let was = beside(&cad);
        crate::assembly::place(&mut cad, id, Some(DVec3::new(-200.0, up, 150.0)), None, None, None, None);
        crate::commands::rebuild(&mut cad, &mut k.0);
        let t = std::time::Instant::now();
        until(&mut cad, &mut k, |cad| {
            let a = &cad.asm.as_ref().unwrap().a;
            a.plugin_features.iter().filter(|f| f.command == "route").filter(|f| f.inputs["points"][0]["component"].as_str().is_some_and(|c| c.starts_with("Pump"))).all(|f| f.inputs["points"][0]["point"][2] == 150.0)
        });
        println!("followed in {} ms", t.elapsed().as_millis());
        let said = run(&mut cad, &mut k, "check", serde_json::json!({}));
        assert!(said.contains("No pipe or fitting runs into anything"), "{said}");
        let now = beside(&cad);
        assert!(was.iter().zip(&now).all(|(a, b)| a.distance(*b) < 0.01), "{was:?} {now:?}");
        // Changed after it: they stay there.
        run(&mut cad, &mut k, "route", serde_json::json!({"feature": "Route1", "bolts": false}));
        assert!(was.iter().zip(&beside(&cad)).all(|(a, b)| a.distance(*b) < 0.01), "{was:?} {:?}", beside(&cad));
        // Issue #68: changed through the same points it began with, a route has
        // ends of its own, not on what it made; and its flanges are one part.
        for flanged in [false, true] {
            let (mut cad, mut k) = new();
            let mut at = |last: f64, more: serde_json::Value| {
                let mut args = serde_json::json!({"points": [[0, 0, 0], [last, 0, 0], [last, 0, 900]], "standard": "ASME Sch 40", "size": "DN80 (3 in)"});
                more.as_object().unwrap().iter().for_each(|(n, v)| args[n] = v.clone());
                if flanged {
                    args["valves"] = serde_json::json!([[last / 2.0, 0, 0]]);
                }
                let said = run(&mut cad, &mut k, "route", args);
                println!("{said}");
                assert!(!said.contains("on the port") && !said.contains("Warning"), "{said}");
                let a = &cad.asm.as_ref().unwrap().a;
                let f = a.plugin_features.iter().find(|f| f.name == "Route1").unwrap();
                let path: Vec<DVec3> = serde_json::from_value(f.data["path"].clone()).unwrap();
                assert!(path[0].length() < 1e-6 && path.last().unwrap().distance(DVec3::new(last, 0.0, 900.0)) < 1e-6, "{path:?}");
                let flanges = |f: &dyn Fn(&str) -> bool| a.parts.iter().filter(|p| p.doc.name.contains("lange") && f(&p.doc.name)).count();
                (a.comps.len(), flanges(&|_| true))
            };
            let first = at(1500.0, serde_json::json!({}));
            let again = at(1500.0, serde_json::json!({"feature": "Route1"}));
            assert_eq!(first, again);
            let longer = at(1900.0, serde_json::json!({"feature": "Route1"}));
            assert_eq!(first.0, longer.0);
            assert_eq!(longer.1, flanged as usize, "flanges of one kind");
        }
        // The same in glued plastic, with a branch.
        let (mut cad, mut k) = new();
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Pump", "size": "DN50 (2 in)", "at": [[0, 0, 0]]}));
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Tank", "size": "DN50 (2 in)", "at": [[1900, 0, 700]], "turn": 180}));
        let (from, to) = (port(&cad, "Pump", "discharge"), port(&cad, "Tank", "inlet"));
        let pvc = "PVC-U, PN16";
        let said = run(&mut cad, &mut k, "route", serde_json::json!({"points": [from, to], "standard": pvc, "stub": 900, "valves": [[from[0], from[1] + 300.0, from[2]]], "tees": [[from[0], from[1] + 650.0, from[2]]], "branch_turn": 180}));
        println!("{said}");
        assert!(!said.contains("Warning"), "{said}");
        let branch = port(&cad, "Tee", "branch");
        let said = run(&mut cad, &mut k, "route", serde_json::json!({"points": [branch, [branch[0] - 500.0, branch[1] + 400.0, branch[2] - 300.0]], "standard": pvc}));
        println!("{said}");
        let free = port(&cad, "Pipe", "end");
        run(&mut cad, &mut k, "fitting", serde_json::json!({"at": [free], "standard": pvc, "glued_type": "Ball valve"}));
        let low = [port(&cad, "Pump", "suction"), port(&cad, "Tank", "outlet")];
        let said = run(&mut cad, &mut k, "route", serde_json::json!({"points": low, "standard": pvc, "stock": 500}));
        println!("{said}");
        let said = run(&mut cad, &mut k, "check", serde_json::json!({}));
        println!("{said}");
        assert!(said.contains("No pipe or fitting runs into anything"), "{said}");
        if let Ok(f) = std::env::var("MENDY_ROUTING_SAVE") {
            std::fs::write(f.replace(".mcasm", " pvc.mcasm"), cad.asm.as_ref().unwrap().a.to_json()).unwrap();
        }
        // Issue #89: joints in the middle of pipes, closed and taken apart,
        // and one in glued plastic.
        let (mut cad, mut k) = new();
        for (z, more) in [(0.0, serde_json::json!({})), (400.0, serde_json::json!({"flanged_type": "Slip-on"})), (800.0, serde_json::json!({"standard": pvc}))] {
            let mut args = serde_json::json!({"points": [[0, 0, z], [900, 0, z]], "size": "DN80 (3 in)", "flanged": [[450, 0, z]], "auto": false});
            more.as_object().unwrap().iter().for_each(|(n, v)| args[n] = v.clone());
            println!("{}", run(&mut cad, &mut k, "route", args));
        }
        {
            let a = &cad.asm.as_ref().unwrap().a;
            let of = |tag: &str| a.comps.iter().filter(|c| c.tag.as_ref().is_some_and(|t| t.tag.starts_with(tag))).count();
            assert_eq!((of("joint1in"), of("joint1out"), of("joint1gasket")), (3, 3, 3));
        }
        if let Ok(f) = std::env::var("MENDY_ROUTING_SAVE") {
            std::fs::write(f.replace(".mcasm", " joints.mcasm"), cad.asm.as_ref().unwrap().a.to_json()).unwrap();
        }
        // A tank in the way of the first solution.
        let (mut cad, mut k) = new();
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Pump", "size": "DN50 (2 in)", "at": [[0, 0, 0]]}));
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Tank", "size": "DN50 (2 in)", "at": [[4000, 0, 0]], "turn": 180}));
        let ends = [port(&cad, "Pump", "discharge"), port(&cad, "Tank", "outlet")];
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Tank", "size": "DN50 (2 in)", "at": [[1700, 0, 0]]}));
        let said = run(&mut cad, &mut k, "route", serde_json::json!({"points": ends}));
        println!("{said}");
        assert!(!said.contains("Warning"), "{said}");
        let said = run(&mut cad, &mut k, "check", serde_json::json!({}));
        assert!(said.contains("No pipe or fitting runs into anything"), "{said}");
        // A click anywhere on a part takes its best free port, and that one
        // goes along when the part is moved.
        let (mut cad, mut k) = new();
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Pump", "size": "DN50 (2 in)", "at": [[0, 0, 0]]}));
        run(&mut cad, &mut k, "equipment", serde_json::json!({"type": "Tank", "size": "DN50 (2 in)", "at": [[1900, 0, 700]], "turn": 180}));
        let tank = cad.asm.as_ref().unwrap().a.comps.iter().find(|c| cad.asm.as_ref().unwrap().a.comp_name(c.id).starts_with("Tank")).unwrap().id;
        let on = |cad: &Cad, comp: &str| {
            let a = cad.asm.as_ref().unwrap();
            let far = |f: usize| mcp::point_on_face(cad, f).filter(|p| edit::ports(&a.a, a.a.comps.iter().find(|c| a.a.comp_name(c.id).starts_with(comp)).unwrap()).iter().all(|q| p.distance(DVec3::from_array(q.at)) > 60.0));
            (0..cad.out.faces.len()).filter(|f| a.comp_of(&crate::state::Sel::Face(*f)).is_some_and(|c| a.a.comp_name(c).starts_with(comp))).find_map(far).unwrap().to_array()
        };
        let (p, q) = (on(&cad, "Pump"), on(&cad, "Tank"));
        for _ in 0..2 {
            let said = run(&mut cad, &mut k, "route", serde_json::json!({"points": [p, q]}));
            println!("{said}");
            assert!(said.contains("The start is on the port") && said.contains("The end is on the port") && !said.contains("Warning"), "{said}");
        }
        // (The points are on these ports from now on.)
        let ends = |cad: &Cad| cad.asm.as_ref().unwrap().a.plugin_features.iter().filter(|f| f.command == "route").map(|f| serde_json::json!([f.inputs["points"][0]["on"], f.inputs["points"][1]["on"]])).collect::<Vec<_>>();
        let was = ends(&cad);
        assert!(was.len() == 2 && was[0][0]["port"] != was[1][0]["port"] && was[0][1]["port"] != was[1][1]["port"], "{was:?}");
        let at = port(&cad, "Tank", was[0][1]["port"].as_str().unwrap());
        let up = cad.asm.as_ref().unwrap().a.comp(tank).unwrap().pose.t;
        crate::assembly::place(&mut cad, tank, Some(up + DVec3::new(400.0, 0.0, 200.0)), None, None, None, None);
        crate::commands::rebuild(&mut cad, &mut k.0);
        let to = DVec3::from_array(at) + DVec3::new(400.0, 0.0, 200.0);
        until(&mut cad, &mut k, |cad| {
            let f = cad.asm.as_ref().unwrap().a.plugin_features.iter().find(|f| f.name == "Route1").unwrap();
            f.data["path"].as_array().and_then(|p| serde_json::from_value::<DVec3>(p.last()?.clone()).ok()).is_some_and(|p| p.distance(to) < 0.01)
        });
        assert_eq!(ends(&cad)[0][1]["port"], was[0][1]["port"]);
        let said = run(&mut cad, &mut k, "check", serde_json::json!({}));
        println!("{said}");
        assert!(said.contains("No pipe or fitting runs into anything"), "{said}");
    }

    /// Issue #74: a tee that stays is the same component when another one
    /// before it is taken out, so that the route on its branch follows it.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn routing_from_its_folder_keeps_the_branch() {
        use bevy::math::DVec3;
        use serde_json::json;
        let Ok(dir) = std::env::var("MENDY_ROUTING") else { return };
        let r = read_folder(Path::new(&dir)).0.into_iter().find(|p| p.manifest.name == "Routing").unwrap();
        have(&r);
        let route = r.manifest.commands.iter().find(|c| c.id == "route").unwrap().clone();
        let run = |cad: &mut Cad, k: &mut KernelRes, args: serde_json::Value| {
            let said = tools::run(cad, &mut k.0, &r, &route, &args).unwrap_or_else(|e| panic!("{args}: {e}"));
            assert!(said.get("isError").is_none(), "{args}: {said}");
            crate::commands::rebuild(cad, &mut k.0);
        };
        let tee = |cad: &Cad, tag: &str| cad.asm.as_ref().unwrap().a.comps.iter().find(|c| c.tag.as_ref().is_some_and(|t| t.tag == tag)).map(|c| c.id);
        let start = |cad: &Cad| -> DVec3 { serde_json::from_value(cad.asm.as_ref().unwrap().a.plugin_features[1].data["path"][0].clone()).unwrap() };
        for by_list in [false, true] {
            let (mut cad, mut k) = (Cad { home: false, ..Cad::default() }, KernelRes(mendy_kernel::Kernel::new(), Default::default()));
            crate::assembly::start_new(&mut cad);
            let pvc = json!({"standard": "PVC-U, PN10", "glued_size": "d63"});
            let with = |more: serde_json::Value| {
                let mut a = pvc.clone();
                a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                a
            };
            run(&mut cad, &mut k, with(json!({"points": [[0, 0, 0], [9000, 0, 0]], "auto": false, "tees": [[3000, 0, 0], [6000, 0, 0]]})));
            let second = tee(&cad, "tee2").unwrap();
            let a = &cad.asm.as_ref().unwrap().a;
            let branch = edit::ports(a, a.comp(second).unwrap()).into_iter().find(|p| p.name == "branch").unwrap().at;
            run(&mut cad, &mut k, with(json!({"points": [branch, [branch[0], branch[1] + 1500.0, branch[2]]], "auto": false})));
            assert_eq!(cad.asm.as_ref().unwrap().a.plugin_features[1].inputs["points"][0]["on"]["id"], second);
            let before = start(&cad);
            if by_list {
                run(&mut cad, &mut k, json!({"feature": "Route1", "tees": [[6000, 0, 0]]}));
            } else {
                let first = tee(&cad, "tee1").unwrap();
                cad.selection = vec![crate::state::Sel::Comp(first)];
                crate::assembly::delete_selected(&mut cad);
                until(&mut cad, &mut k, |cad| cad.asm.as_ref().unwrap().a.comps.iter().filter(|c| c.tag.as_ref().unwrap().tag.starts_with("pipe") && c.tag.as_ref().unwrap().feature == Some(cad.asm.as_ref().unwrap().a.plugin_features[0].id)).count() == 2);
            }
            assert_eq!((tee(&cad, "tee1"), tee(&cad, "tee2")), (Some(second), None), "by_list {by_list}");
            run(&mut cad, &mut k, json!({"feature": "Route1", "tees": [[7000, 0, 0]]}));
            assert_eq!(tee(&cad, "tee1"), Some(second));
            until(&mut cad, &mut k, |cad| start(cad).distance(before + DVec3::X * 1000.0) < 0.01);
            // One put in before it.
            run(&mut cad, &mut k, json!({"feature": "Route1", "tees": [[2000, 0, 0], [7000, 0, 0]]}));
            assert_eq!(tee(&cad, "tee2"), Some(second));
            assert!(start(&cad).distance(before + DVec3::X * 1000.0) < 0.01);
            // Its own tee deleted: the branch says so, also after it was made
            // again for another reason, until it is edited.
            let told = |cad: &Cad| feature::let_go_of(cad, cad.asm.as_ref().unwrap().a.plugin_features[1].id);
            assert_eq!(told(&cad), None);
            cad.selection = vec![crate::state::Sel::Comp(second)];
            crate::assembly::delete_selected(&mut cad);
            assert!(told(&cad).is_some_and(|t| t.starts_with("No longer connected to Tee")) && cad.status.contains("No longer connected"), "{:?} {}", told(&cad), cad.status);
            until(&mut cad, &mut k, |cad| tee(cad, "tee2").is_none());
            follows::remake(cad.asm.as_ref().unwrap().a.plugin_features[1].id);
            for _ in 0..200 {
                until(&mut cad, &mut k, |_| true);
                follows::system(&mut cad, &mut k);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(told(&cad).is_some());
            assert!(feature::let_go_of(&cad, cad.asm.as_ref().unwrap().a.plugin_features[0].id).is_none());
            let at = start(&cad);
            feature::ask_edit(cad.asm.as_ref().unwrap().a.plugin_features[1].id);
            until(&mut cad, &mut k, |_| feature::open());
            until(&mut cad, &mut k, |cad| told(cad).is_none());
            feature::answer(true);
            until(&mut cad, &mut k, |_| !feature::open());
            assert!(told(&cad).is_none() && start(&cad).distance(at) < 0.01);
        }
    }

    /// Issue #66: a valve from the library, dropped on a pipe of a route,
    /// goes into that route; deleted, the pipe is whole again.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn routing_from_its_folder_takes_a_valve() {
        use bevy::math::DVec3;
        use serde_json::json;
        let Ok(dir) = std::env::var("MENDY_ROUTING") else { return };
        let r = read_folder(Path::new(&dir)).0.into_iter().find(|p| p.manifest.name == "Routing").unwrap();
        have(&r);
        let command = |id: &str| r.manifest.commands.iter().find(|c| c.id == id).unwrap().clone();
        let item = |id: &str| r.manifest.library.as_ref().unwrap().items.iter().find(|i| i.id == id).unwrap().clone();
        let run = |cad: &mut Cad, k: &mut KernelRes, id: &str, args: serde_json::Value| {
            let said = tools::run(cad, &mut k.0, &r, &command(id), &args).unwrap_or_else(|e| panic!("{id} {args}: {e}"));
            assert!(said.get("isError").is_none(), "{id} {args}: {said}");
            crate::commands::rebuild(cad, &mut k.0);
        };
        let (mut cad, mut k) = (Cad { home: false, ..Cad::default() }, KernelRes(mendy_kernel::Kernel::new(), Default::default()));
        crate::assembly::start_new(&mut cad);
        run(&mut cad, &mut k, "route", json!({"points": [[0, 0, 0], [6000, 0, 0]], "size": "DN50 (2 in)", "auto": false, "tees": [[3000, 0, 0], [4500, 0, 0]], "branch_turns": "0, 90"}));
        let tagged = |cad: &Cad, tag: &str| -> Vec<String> {
            let a = &cad.asm.as_ref().unwrap().a;
            let mut l: Vec<String> = a.comps.iter().filter(|c| c.tag.as_ref().unwrap().tag.starts_with(tag)).map(|c| format!("{} {}", c.tag.as_ref().unwrap().tag, a.comp_name(c.id))).collect();
            l.sort();
            l
        };
        let inputs = |cad: &Cad| cad.asm.as_ref().unwrap().a.plugin_features[0].inputs.clone();
        let undos = |cad: &Cad| cad.asm.as_ref().unwrap().undo_len();
        assert_eq!((tagged(&cad, "pipe").len(), tagged(&cad, "tee").len()), (3, 2));
        // Dropped on the round face of the first pipe: Route1 opens with it.
        let valve = item("ball-valve-dn50");
        let on = points::known(&cad, DVec3::new(1000.0, 30.15, 0.0));
        assert!(on.kind == "face" && on.axis.is_some(), "{on:?}");
        assert_eq!(library::onto(&cad, &r, &valve, &on).unwrap().name, "Route1");
        // Issue #89: a flange goes there too, a pump does not.
        assert_eq!(library::onto(&cad, &r, &item("weld-neck-flange-dn50"), &on).unwrap().name, "Route1");
        assert!(r.manifest.library.as_ref().unwrap().items.iter().filter(|i| i.group == "Equipment").all(|i| library::onto(&cad, &r, i, &on).is_none()));
        let undo = undos(&cad);
        library::drop_for_tests(&r, &valve, on);
        library::system(&mut cad, &mut k);
        until(&mut cad, &mut k, |cad| feature::open() && !tagged(cad, "valve1").is_empty());
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!(undos(&cad), undo + 1);
        let i = inputs(&cad);
        // Its point dragged, which does not end on the pipe: it is put there.
        feature::ask_edit(cad.asm.as_ref().unwrap().a.plugin_features[0].id);
        until(&mut cad, &mut k, |_| feature::open());
        let mut off = i["valves"].clone();
        off[0]["point"] = json!([1200.0, 80.0, 5.0]);
        feature::set_for_tests("valves", off);
        until(&mut cad, &mut k, |cad| inputs(cad)["valves"][0]["point"] == json!([1200.0, 0.0, 0.0]));
        feature::answer(false);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!(inputs(&cad), i);
        assert_eq!((i["valves"][0]["item"]["id"].as_str(), i["valves"][0]["point"].clone()), (Some("ball-valve-dn50"), json!([1000.0, 0.0, 0.0])));
        assert!(tagged(&cad, "valve1").iter().any(|n| n.contains("Ball valve")), "{:?}", tagged(&cad, "valve1"));
        assert_eq!((tagged(&cad, "pipe").len(), cad.asm.as_ref().unwrap().a.plugin_features.len()), (4, 1));
        // The AI: in the middle of a pipe, one of another size.
        let said = crate::mcp::perform(&mut cad, &mut k.0, "library_items", &json!({"item": "gate-valve-dn80", "at": [2000, 0, 0]}));
        crate::commands::rebuild(&mut cad, &mut k.0);
        assert!(said.to_string().contains("Valve 2 is made in the size of the pipe, DN50, not in DN80"), "{said}");
        assert_eq!((tagged(&cad, "pipe").len(), inputs(&cad)["valves"].as_array().unwrap().len()), (5, 2));
        assert!(tagged(&cad, "valve1").iter().any(|n| n.contains("Ball valve")) && tagged(&cad, "valve2").iter().any(|n| n.contains("Gate valve")));
        // Issue #66: in a tee there is no room for it. It stands on its own,
        // and that is said.
        let was = (cad.asm.as_ref().unwrap().a.clone(), inputs(&cad));
        let said = crate::mcp::perform(&mut cad, &mut k.0, "library_items", &json!({"item": "gate-valve-dn50", "at": [3005, 0, 0]}));
        assert!(said.to_string().contains("did not go into Route1"), "{said}");
        assert_eq!(inputs(&cad), was.1);
        cad.asm.as_mut().unwrap().a = was.0;
        cad.needs_rebuild = true;
        crate::commands::rebuild(&mut cad, &mut k.0);
        // Deleted, the first tee closes its pipe, and the other keeps its angle.
        let before = (tagged(&cad, ""), inputs(&cad));
        let undo = undos(&cad);
        let delete = |cad: &mut Cad, k: &mut KernelRes, tag: &str| {
            let c = cad.asm.as_ref().unwrap().a.comps.iter().find(|c| c.tag.as_ref().unwrap().tag == tag).unwrap().id;
            // By one of its faces, as a click selects it.
            let a = cad.asm.as_ref().unwrap();
            let face = (0..cad.out.faces.len()).map(crate::state::Sel::Face).find(|f| a.comp_of(f) == Some(c)).unwrap();
            cad.selection = vec![face];
            crate::assembly::delete_selected(cad);
            crate::commands::rebuild(cad, &mut k.0);
        };
        delete(&mut cad, &mut k, "tee1");
        until(&mut cad, &mut k, |cad| tagged(cad, "pipe").len() == 4);
        let i = inputs(&cad);
        assert_eq!((i["tees"].as_array().unwrap().len(), i["branch_turns"].as_str(), tagged(&cad, "tee").len()), (1, Some("90"), 1));
        assert_eq!(undos(&cad), undo + 1, "one step");
        assert!(cad.asm.as_mut().unwrap().step(true));
        cad.needs_rebuild = true;
        until(&mut cad, &mut k, |_| true);
        assert_eq!((tagged(&cad, ""), inputs(&cad)), before);
        // A flange of a valve is a part of it.
        delete(&mut cad, &mut k, "valve1in");
        until(&mut cad, &mut k, |cad| tagged(cad, "pipe").len() == 4);
        assert!(tagged(&cad, "valve2").is_empty() && tagged(&cad, "valve1").iter().any(|n| n.contains("Gate valve")), "{:?}", tagged(&cad, "valve"));
        // A fitting put on the body of a pump says which port it took.
        run(&mut cad, &mut k, "equipment", json!({"type": "Pump", "size": "DN50 (2 in)", "at": [[0, 0, 3000]]}));
        let a = cad.asm.as_ref().unwrap();
        let pump = a.a.comps.iter().find(|c| a.a.comp_name(c.id).starts_with("Pump")).unwrap();
        let free = edit::ports(&a.a, pump);
        let body = (0..cad.out.faces.len()).filter(|f| a.comp_of(&crate::state::Sel::Face(*f)) == Some(pump.id)).filter_map(|f| mcp::point_on_face(&cad, f)).find(|p| free.iter().all(|q| p.distance(DVec3::from_array(q.at)) > 60.0)).unwrap();
        let mut given = valve.inputs.clone();
        given.insert("at".into(), json!([points::known(&cad, body).value(&cad)]));
        feature::begin(&mut cad, &r, &command("fitting"), Some(given), None, None);
        until(&mut cad, &mut k, |cad| cad.asm.as_ref().unwrap().a.plugin_features.iter().any(|f| f.command == "fitting"));
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        let f = cad.asm.as_ref().unwrap().a.plugin_features.iter().find(|f| f.command == "fitting").unwrap().inputs.clone();
        let port = free.iter().find(|q| f["at"][0]["on"]["port"] == q.name.as_str()).unwrap_or_else(|| panic!("{f}"));
        assert!(serde_json::from_value::<DVec3>(f["at"][0]["point"].clone()).unwrap().distance(DVec3::from_array(port.at)) < 1e-6);
    }

    /// Issue #89: bolts, nuts and washers each as a part, in every size, and
    /// those of the user's choice.
    #[cfg(unix)]
    #[test]
    #[ignore]
    fn routing_from_its_folder_with_bolts() {
        use serde_json::json;
        let Ok(dir) = std::env::var("MENDY_ROUTING") else { return };
        let r = read_folder(Path::new(&dir)).0.into_iter().find(|p| p.manifest.name == "Routing").unwrap();
        have(&r);
        let c = r.manifest.commands.iter().find(|c| c.id == "route").unwrap().clone();
        let pvc = |d: &str| json!({"standard": "PVC-U, PN16", "glued_size": d});
        for (size, bolts, d, n) in [
            (json!({"size": "DN15 (1/2 in)"}), "Bolts M12 x 55, 4 pcs, A2-70", 12.0, 4),
            (json!({"size": "DN50 (2 in)"}), "Bolts M16 x 65, 4 pcs, A2-70", 16.0, 4),
            (json!({"size": "DN50 (2 in)", "flanged_type": "Slip-on", "bolt_size": "M12", "bolt_length": "80 mm"}), "Bolts M12 x 80, 4 pcs, A2-70", 12.0, 4),
            (json!({"size": "DN200 (8 in)"}), "Bolts M20 x 90, 12 pcs, A2-70", 20.0, 12),
            (json!({"size": "DN50 (2 in)", "standard": "ASME Sch 40"}), "Bolts 5/8 in x 2 3/4 in, 4 pcs, A2-70", 15.875, 4),
            (pvc("d32"), "", 12.0, 4),
            (pvc("d63"), "Bolts M16 x 90, 4 pcs, A2-70", 16.0, 4),
            (pvc("d110"), "", 16.0, 8),
        ] {
            let (mut cad, mut k) = (Cad { home: false, ..Cad::default() }, KernelRes(mendy_kernel::Kernel::new(), Default::default()));
            crate::assembly::start_new(&mut cad);
            let mut args = json!({"points": [[0, 0, 0], [2000, 0, 0]], "auto": false, "flanged": [[1000, 0, 0]], "bolt_rows": "Bolts, nuts and washers", "bolt_material": "Stainless steel A2-70"});
            args.as_object_mut().unwrap().extend(size.as_object().unwrap().clone());
            let said = tools::run(&mut cad, &mut k.0, &r, &c, &args).unwrap_or_else(|e| panic!("{size}: {e}"));
            assert!(said.get("isError").is_none(), "{size}: {said}");
            let built = |start: &str| {
                let p = cad.asm.as_ref().unwrap().a.parts.iter().find(|p| p.doc.name.starts_with(start)).unwrap_or_else(|| panic!("{size} {start}"));
                let out = mendy_kernel::Kernel::new().rebuild(&p.doc, None);
                assert!(out.errors.is_empty(), "{size} {start}: {:?}", out.errors);
                (p.doc.name.clone(), out.solid_count, out.volume)
            };
            let (name, count, _) = built("Bolts ");
            assert!((bolts.is_empty() || name == bolts) && count == n, "{name} {count}");
            // Each has its hole.
            let one = (0.75f64.sqrt() * (1.5f64 * d).powi(2) - std::f64::consts::PI * d * d / 4.0) * 0.9 * d;
            let (name, count, volume) = built("Nuts ");
            assert!(count == n && (volume / n as f64 - one).abs() < 0.01 * one, "{name}: {count}, {volume} for {one}");
            let (name, count, volume) = built("Washers ");
            let one = std::f64::consts::PI / 4.0 * d * d * (1.85f64.powi(2) - 1.0) * if d < 12.5 { 2.5 } else { 3.0 };
            assert!(count == 2 * n && (volume / (2 * n) as f64 - one).abs() < 0.01 * one, "{name}: {count}, {volume} for {one}");
        }
    }

    /// Issue #65: a route made before there were joints to choose keeps its
    /// couplings when something else of it is changed.
    #[test]
    #[ignore]
    #[cfg(unix)]
    fn routing_from_its_folder_keeps_old_couplings() {
        use serde_json::json;
        let Ok(dir) = std::env::var("MENDY_ROUTING") else { return };
        let r = read_folder(Path::new(&dir)).0.into_iter().find(|p| p.manifest.name == "Routing").unwrap();
        have(&r);
        let c = r.manifest.commands.iter().find(|c| c.id == "route").unwrap().clone();
        let (mut cad, mut k) = (Cad { home: false, ..Cad::default() }, KernelRes(mendy_kernel::Kernel::new(), Default::default()));
        crate::assembly::start_new(&mut cad);
        let run = |cad: &mut Cad, k: &mut KernelRes, args: serde_json::Value| {
            let said = tools::run(cad, &mut k.0, &r, &c, &args).unwrap();
            assert!(said.get("isError").is_none(), "{said}");
            crate::commands::rebuild(cad, &mut k.0);
        };
        let couplings = |cad: &Cad| { let a = &cad.asm.as_ref().unwrap().a; a.comps.iter().filter(|c| a.comp_name(c.id).starts_with("Coupling")).count() };
        let line = json!({"points": [[0, 0, 0], [14000, 0, 0]], "standard": "PVC-U, PN10", "glued_size": "d50", "auto": false, "stock": 6000});
        // A new one has sockets.
        run(&mut cad, &mut k, line.clone());
        assert_eq!(couplings(&cad), 0);
        let mut old = line;
        old["joints"] = "Coupling".into();
        old["points"] = json!([[0, 0, 500], [14000, 0, 500]]);
        run(&mut cad, &mut k, old);
        assert_eq!(couplings(&cad), 2);
        let f = &mut cad.asm.as_mut().unwrap().a.plugin_features[1];
        assert!(f.inputs.as_object_mut().unwrap().remove("joints").is_some());
        let (id, name) = (f.id, f.name.clone());
        run(&mut cad, &mut k, json!({"feature": name, "paint": true, "color": "#2f7fd6"}));
        assert_eq!(couplings(&cad), 2);
        // By hand, too.
        cad.asm.as_mut().unwrap().a.plugin_features[1].inputs.as_object_mut().unwrap().remove("joints");
        feature::ask_edit(id);
        until(&mut cad, &mut k, |_| feature::open());
        feature::set_for_tests("color", json!("#a03020"));
        until(&mut cad, &mut k, |cad| cad.asm.as_ref().unwrap().a.plugin_features[1].inputs["color"] == "#a03020");
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!((couplings(&cad), cad.asm.as_ref().unwrap().a.plugin_features[1].inputs["joints"].as_str()), (2, Some("Coupling")));
    }

    /// The program goes on, frame by frame, until this is so.
    #[cfg(unix)]
    fn until(cad: &mut Cad, k: &mut KernelRes, so: impl Fn(&Cad) -> bool) {
        let begin = std::time::Instant::now();
        while !so(cad) || cad.needs_rebuild {
            assert!(begin.elapsed().as_secs() < 60, "waited in vain: {:?} {}", feature::error_for_tests(), cad.status);
            feature::system(cad, k);
            if !feature::open() {
                follows::system(cad, k);
            }
            if cad.needs_rebuild {
                crate::commands::rebuild(cad, &mut k.0);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Pad on Face of the Workshop Kit: a feature of a part. Edited, it is
    /// where it was, and what was built on it still finds it.
    #[cfg(unix)]
    #[test]
    fn a_plugin_feature_in_a_part() {
        if Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let (found, _) = read_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins"));
        let kit = found.into_iter().find(|p| p.manifest.name == "Workshop Kit").unwrap();
        have(&kit);
        let cmd = kit.manifest.commands.iter().find(|c| c.id == "pad").unwrap().clone();
        let mut cad = Cad { home: false, ..Cad::default() };
        let mut k = KernelRes(mendy_kernel::Kernel::new(), Default::default());
        crate::mcp::perform(&mut cad, &mut k.0, "box", &serde_json::json!({"corner": [0, 0, 0], "size": [40, 30, 10], "name": "Block"}));
        crate::commands::rebuild(&mut cad, &mut k.0);
        let (features, undo) = (cad.doc.features.len(), cad.undo.len());
        let face = |cad: &Cad, at: [f64; 3]| {
            let mut v = edit::value(cad, &edit::resolve(cad, &["face".into()], &serde_json::json!(at)).unwrap());
            v["point"] = serde_json::json!(at);
            v
        };
        let given = serde_json::json!({"faces": [face(&cad, [20.0, 20.0, 10.0])], "diameter": 10, "height": 3});
        feature::begin(&mut cad, &kit, &cmd, given.as_object().cloned(), None, None);
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!(cad.undo.len(), undo + 1, "{}", cad.status);
        let made = cad.doc.features.len() - features;
        assert!(made > 0);
        assert_eq!((cad.doc.plugin_features[0].name.as_str(), cad.doc.folders[0].features.len()), ("Pad1", made));
        // A round on the pad's rim, by the user.
        let r = crate::mcp::perform(&mut cad, &mut k.0, "fillet", &serde_json::json!({"edges": [[25, 20, 13]], "radius": 0.5, "name": "Rim"}));
        assert!(r.get("isError").is_none(), "{r}");
        let was: Vec<_> = cad.doc.features.iter().map(|f| (f.id, f.name.clone())).collect();
        // Edited: the part is rolled back to it; Cancel brings all back.
        let id = cad.doc.plugin_features[0].id;
        let before = cad.doc.clone();
        feature::ask_edit(id);
        until(&mut cad, &mut k, |_| feature::open());
        assert_eq!(cad.doc.rollback, Some(features));
        feature::answer(false);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!(cad.doc, before);
        // Twice as wide would leave the rim's fillet lost; as tall again does not.
        feature::ask_edit(id);
        until(&mut cad, &mut k, |_| feature::open());
        feature::set_for_tests("height", serde_json::json!(3.2));
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!(cad.doc.rollback, None);
        assert_eq!(cad.doc.features.iter().map(|f| (f.id, f.name.clone())).collect::<Vec<_>>(), was);
        assert_eq!(cad.doc.plugin_features[0].inputs["height"], 3.2);
        let top = cad.out.bbox.unwrap().1.z;
        assert!((top - 13.2).abs() < 1e-6, "{top}");
        // A second one is another feature, and its names are its own.
        let given = serde_json::json!({"faces": [face(&cad, [8.0, 8.0, 10.0])], "diameter": 6, "height": 2});
        feature::begin(&mut cad, &kit, &cmd, given.as_object().cloned(), None, None);
        feature::answer(true);
        until(&mut cad, &mut k, |_| !feature::open());
        assert_eq!(cad.doc.plugin_features.len(), 2);
        let mut names: Vec<_> = cad.doc.features.iter().map(|f| f.name.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), cad.doc.features.len());
        // Kept in the file; deleted, with all it made.
        let d: mendy_document::Document = serde_json::from_str(&serde_json::to_string(&cad.doc).unwrap()).unwrap();
        assert_eq!(d.plugin_features, cad.doc.plugin_features);
        let id = cad.doc.plugin_features[1].id;
        feature::delete(&mut cad, id);
        crate::commands::rebuild(&mut cad, &mut k.0);
        assert_eq!((cad.doc.plugin_features.len(), cad.doc.features.len()), (1, was.len()));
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
        let part = Edits { part: true, assembly: false };
        let by = edit::By::new("Workshop Kit", &kit.dir, part);
        let ask = |cad: &Cad, k: &mendy_kernel::Kernel, id: &str, format: Option<Format>, edits: Edits, more: serde_json::Value| -> Done {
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
        let d = ask(&cad, &k, "round", None, part, serde_json::json!({"inputs": {"edges": [edge], "radius": 3}}));
        let undo = cad.undo.len();
        assert_eq!(edit::apply(&mut cad, &mut k, &by, &d.edit.unwrap(), false), Ok(1));
        assert_eq!(cad.undo.len(), undo + 1);
        let rounded = volume(&mut cad, &mut k);
        let cut = 40.0 * 9.0 * (1.0 - std::f64::consts::PI / 4.0);
        assert!((before - rounded - cut).abs() < 1.0, "{before} -> {rounded}");
        // Pad on Face: on the top, standing up.
        let top = edit::value(&cad, &edit::resolve(&cad, &["face".into()], &serde_json::json!([20, 20, 10])).unwrap());
        let d = ask(&cad, &k, "pad", None, part, serde_json::json!({"inputs": {"faces": [top], "diameter": 10, "height": 3}}));
        assert_eq!(edit::apply(&mut cad, &mut k, &by, &d.edit.unwrap(), false), Ok(1));
        let padded = volume(&mut cad, &mut k);
        assert!((padded - rounded - std::f64::consts::PI * 25.0 * 3.0).abs() < 1.0, "{rounded} -> {padded}");
        // Export: its bounding box.
        let out = work_dir().unwrap().join("block.boxes");
        ask(&cad, &k, "boxes", Some(Format::Stl), Edits::default(), serde_json::json!({"action": "export", "output": out}));
        let written = std::fs::read_to_string(&out).unwrap();
        let nums: Vec<f64> = written.lines().nth(1).unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
        assert_eq!(nums.len(), 6);
        assert!((nums[3] - 40.0).abs() < 1e-3 && (nums[5] - 13.0).abs() < 1e-3, "{written}");
        // Import: two boxes, made a part.
        let file = work_dir().unwrap().join("two.boxes");
        std::fs::write(&file, "0 0 0 10 10 10\n# a comment\n20,0,0, 5,5,5\n").unwrap();
        let d = ask(&cad, &k, "boxes", None, Edits::default(), serde_json::json!({"action": "import", "input": file}));
        let part = d.part.unwrap();
        let doc = build_now(part["name"].as_str().unwrap().into(), part["steps"].as_array().unwrap().clone()).unwrap();
        assert_eq!(doc.name, "two");
        // Its panel: a table of the size, a live field, a button.
        let d = ask(&cad, &k, "info", Some(Format::Stl), Edits::default(), serde_json::json!({"panel": {"id": "info", "event": {"type": "open"}, "values": {"density": 2.7}}}));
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

