//! Preferences: how the program looks and behaves, for this user.

use std::sync::Mutex;

use bevy::prelude::*;
use mendy_document::shapes::CenterLines;
use mendy_document::units::Units;
use serde::{Deserialize, Serialize};

use crate::state::DisplayStyle;

pub type Rgb = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Back {
    Gradient,
    Plain,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    // ---- general ----
    /// Of the interface: `lang::ALL`; 0 English.
    pub language: u8,
    /// Color theme: 0 Light, 1 Dark, 2 a plugin's (`theme::chosen`).
    pub theme: u8,
    /// Tablet mode (fingers on a touch screen): 0 Auto (when the browser
    /// says fingers are the pointer), 1 On, 2 Off.
    pub tablet: u8,
    // ---- display ----
    pub style: u8,
    pub perspective: bool,
    pub planes: bool,
    pub relations: bool,
    pub triad: bool,
    /// The Support button in the title bar, until its × is clicked.
    pub support: bool,
    /// The Discord button in the title bar, the same.
    pub discord: bool,
    pub origin: bool,
    /// A grid on the plane one sketches on (`view_aids::grid_plane`).
    pub floor_grid: bool,
    /// Section View: what is cut away is still seen, faintly.
    pub section_rest: bool,
    /// Section View: the faces of the cut are hatched.
    pub section_hatch: bool,
    /// A cube in the corner that shows and turns the view.
    pub view_cube: bool,
    /// The Orientation window comes with the View Selector.
    pub view_selector: bool,
    pub antialias: bool,
    pub edge_width: f32,
    pub sketch_width: f32,
    pub brightness: f32,
    pub shine: f32,
    /// Image Quality: 0 low, 1 medium, 2 high.
    pub quality: u8,
    /// Models of very many faces: 0 Automatic (coarser), 1 Fine (as the
    /// Image Quality), 2 Coarse. Apart from the performance profile.
    pub large_quality: u8,
    /// Performance profile (`perf`): 0 Automatic, 1 Low-End, 2 Balanced,
    /// 3 High Quality, 4 Custom. Only Custom takes `antialias`, `quality`
    /// and the three below as they are.
    pub profile: u8,
    /// Frames a second at most; 0 = as the screen (Custom).
    pub max_fps: u8,
    /// Model edges left out while the view turns: 0 never, 1 on large
    /// models, 2 always (Custom).
    pub light_moving: u8,
    /// Built steps kept to rebuild from: 0 few, 1 normal, 2 many (Custom).
    pub cache: u8,
    /// The modeling kernel, in a build with both: 0 OpenCASCADE, 1 our own
    /// where it can (experimental). (Under a name of its own in the file:
    /// 0.16.0 and 0.16.1, which had ours alone, wrote `"kernel": 1` unasked.)
    #[serde(rename = "modeling_kernel")]
    pub kernel: u8,
    // ---- colors ----
    pub back: Back,
    pub top: Rgb,
    pub bottom: Rgb,
    pub edge: Rgb,
    pub select: Rgb,
    pub hover: Rgb,
    pub under: Rgb,
    pub fully: Rgb,
    pub over: Rgb,
    /// Sketch dimensions: their lines, arrows and values.
    pub dims: Rgb,
    pub part: Rgb,
    // ---- view ----
    pub reverse_wheel: bool,
    pub zoom_to_cursor: bool,
    pub zoom_speed: f32,
    pub rotate_speed: f32,
    /// Seconds that a change of the view takes.
    pub transition: f32,
    // ---- sketch ----
    pub auto_relations: bool,
    pub snap: bool,
    pub normal_to: bool,
    pub input_value: bool,
    /// A box beside the cursor while an entity is drawn, to type its size.
    pub numeric_input: bool,
    /// And a dimension for each value typed there.
    pub numeric_dims: bool,
    /// Construction lines of a center rectangle: 0 from the corners, 1 from
    /// the middles of the sides, 2 none (set in its PropertyManager).
    pub center_lines: u8,
    // ---- new documents ----
    pub units: Units,
    /// 0 as is usual for the language, 1 first angle, 2 third angle.
    pub projection: u8,
    pub paper: u8,
    pub text: f64,
    pub recent: u8,
    // ---- import ----
    /// STL, OBJ and 3MF: planes, cylinders, cones, spheres and tori found in
    /// the triangles (Convert Mesh as the file is opened).
    pub mesh_fit: bool,
    /// How far (mm) the triangles may be from the surfaces found.
    pub mesh_tol: f64,
}

pub const DEFAULT: Prefs = Prefs {
    language: 0,
    theme: 0,
    tablet: 0,
    style: 0,
    perspective: false,
    planes: false,
    relations: true,
    support: true,
    discord: true,
    triad: true,
    origin: true,
    floor_grid: false,
    section_rest: true,
    section_hatch: true,
    view_cube: false,
    view_selector: true,
    antialias: true,
    edge_width: 1.4,
    sketch_width: 2.0,
    brightness: 1.0,
    shine: 0.55,
    quality: 1,
    large_quality: 0,
    profile: 0,
    max_fps: 0,
    light_moving: 1,
    cache: 1,
    kernel: 0,
    back: Back::Gradient,
    top: [0.74, 0.80, 0.88],
    bottom: [0.97, 0.98, 0.99],
    edge: [0.05, 0.05, 0.08],
    select: [0.15, 0.5, 1.0],
    hover: [1.0, 0.5, 0.0],
    under: [0.0, 0.1, 0.95],
    fully: [0.0, 0.0, 0.0],
    over: [0.9, 0.0, 0.0],
    dims: [0.05, 0.45, 0.55],
    part: [0.78, 0.80, 0.84],
    reverse_wheel: false,
    zoom_to_cursor: true,
    zoom_speed: 1.0,
    rotate_speed: 1.0,
    transition: 0.35,
    auto_relations: true,
    snap: true,
    normal_to: true,
    input_value: true,
    numeric_input: false,
    numeric_dims: true,
    center_lines: 0,
    units: mendy_document::units::SYSTEMS[0].2,
    projection: 0,
    paper: 0,
    text: 3.0,
    recent: 24,
    mesh_fit: false,
    mesh_tol: 0.05,
};

impl Default for Prefs {
    fn default() -> Self {
        DEFAULT
    }
}

/// Whole looks to start from: background and colors.
pub const SCHEMES: [(&str, Back, Rgb, Rgb, Rgb, Rgb); 6] = [
    ("SolidWorks blue (default)", Back::Gradient, DEFAULT.top, DEFAULT.bottom, DEFAULT.edge, DEFAULT.under),
    ("Plain white", Back::Plain, [1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [0.05, 0.05, 0.08], DEFAULT.under),
    ("Light gray", Back::Gradient, [0.82, 0.83, 0.85], [0.95, 0.95, 0.96], [0.05, 0.05, 0.08], DEFAULT.under),
    ("Warm", Back::Gradient, [0.90, 0.86, 0.78], [0.99, 0.98, 0.95], [0.10, 0.07, 0.05], DEFAULT.under),
    ("Steel", Back::Gradient, [0.42, 0.49, 0.58], [0.78, 0.82, 0.87], [0.03, 0.03, 0.05], [0.0, 0.05, 0.75]),
    ("Dark", Back::Gradient, [0.15, 0.17, 0.21], [0.29, 0.32, 0.37], [0.01, 0.01, 0.02], [0.45, 0.65, 1.0]),
];

/// The viewport goes with the theme, unless its colors were chosen apart.
/// `custom`: the plugin's theme chosen, for theme 2.
pub fn follow_theme(p: &mut Prefs, custom: &str) {
    let themes = crate::plugins::themes::all();
    let named = SCHEMES.iter().any(|s| (s.1, s.2, s.3, s.4) == (p.back, p.top, p.bottom, p.edge)) || themes.iter().filter_map(|t| t.viewport).any(|v| v == (p.back, p.top, p.bottom, p.edge));
    if !named {
        return;
    }
    let theme = themes.iter().find(|t| p.theme == 2 && t.id == custom);
    let dark = p.theme == 1 || theme.is_some_and(|t| t.palette.dark);
    let s = if dark { SCHEMES[5] } else { SCHEMES[0] };
    (p.back, p.top, p.bottom, p.edge, p.under) = (s.1, s.2, s.3, s.4, s.5);
    if let Some(v) = theme.and_then(|t| t.viewport) {
        (p.back, p.top, p.bottom, p.edge) = v;
    }
    p.fully = if dark { [1.0; 3] } else { DEFAULT.fully };
}

static NOW: Mutex<Option<Prefs>> = Mutex::new(None);

pub fn get() -> Prefs {
    if cfg!(test) {
        return DEFAULT;
    }
    *NOW.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(load)
}

/// How shiny a part without an appearance of its own is.
pub fn shine() -> f32 {
    #[cfg(test)]
    let s = TEST_SHINE.with(|s| s.get());
    #[cfg(not(test))]
    let s = get().shine;
    s.min(0.95)
}

pub fn center_lines() -> CenterLines {
    #[cfg(test)]
    let k = TEST_LINES.with(|l| l.get());
    #[cfg(not(test))]
    let k = get().center_lines;
    match k {
        1 => CenterLines::Midpoints,
        2 => CenterLines::None,
        _ => CenterLines::Corners,
    }
}

pub fn set_center_lines(l: CenterLines) {
    #[cfg(test)]
    TEST_LINES.with(|x| x.set(l as u8));
    #[cfg(not(test))]
    let _ = set(Prefs { center_lines: l as u8, ..get() });
}

// Tests run side by side and have no preferences: each its own choice.
#[cfg(test)]
thread_local! {
    static TEST_LINES: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    pub static TEST_SHINE: std::cell::Cell<f32> = const { std::cell::Cell::new(DEFAULT.shine) };
}

fn path() -> Option<std::path::PathBuf> {
    Some(crate::recent::dir()?.join("preferences.json"))
}

fn load() -> Prefs {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    #[allow(unused_mut)]
    let mut p = read(&text);
    // Test hook: MENDY_THEME=1 opens in the Dark theme (debug builds).
    #[cfg(debug_assertions)]
    if let Some(t) = std::env::var("MENDY_THEME").ok().and_then(|t| t.parse().ok()) {
        p.theme = t;
    }
    // And MENDY_LANG=de-DE in German.
    #[cfg(debug_assertions)]
    if let Some(l) = std::env::var("MENDY_LANG").ok().and_then(|l| crate::lang::ALL.iter().position(|a| a.1 == l)) {
        p.language = l as u8;
    }
    p
}

/// Each value that makes sense; the others are as they come.
pub fn read(text: &str) -> Prefs {
    let Ok(serde_json::Value::Object(given)) = serde_json::from_str(text) else { return DEFAULT };
    let Ok(mut all) = serde_json::to_value(DEFAULT) else { return DEFAULT };
    // Settings from before the performance profiles: anti-aliasing or Image
    // Quality changed by hand are kept, as Custom.
    let custom = !given.contains_key("profile") && (given.get("antialias").is_some_and(|v| v.as_bool() != Some(DEFAULT.antialias)) || given.get("quality").is_some_and(|v| v.as_u64() != Some(DEFAULT.quality as u64)));
    if custom {
        all["profile"] = serde_json::json!(crate::perf::CUSTOM);
    }
    // First angle was chosen, when it was not by language yet.
    if given.get("third_angle").and_then(|v| v.as_bool()) == Some(false) && !given.contains_key("projection") {
        all["projection"] = serde_json::json!(1);
    }
    for (k, v) in given {
        let old = all[&k].clone();
        if old.is_null() {
            continue;
        }
        all[&k] = v;
        if serde_json::from_value::<Prefs>(all.clone()).is_err() {
            all[&k] = old;
        }
    }
    serde_json::from_value::<Prefs>(all).unwrap_or(DEFAULT).sound()
}

impl Prefs {
    fn sound(mut self) -> Prefs {
        let c = |v: &mut f32, lo: f32, hi: f32, d: f32| *v = if v.is_finite() { v.clamp(lo, hi) } else { d };
        c(&mut self.edge_width, 0.5, 5.0, 1.4);
        c(&mut self.sketch_width, 0.5, 6.0, 2.0);
        c(&mut self.brightness, 0.3, 2.0, 1.0);
        c(&mut self.shine, 0.0, 1.0, 0.55);
        self.quality = self.quality.min(2);
        self.large_quality = if self.large_quality > 2 { 0 } else { self.large_quality };
        self.kernel = self.kernel.min(1);
        self.profile = self.profile.min(4);
        self.light_moving = self.light_moving.min(2);
        self.cache = self.cache.min(2);
        self.max_fps = match self.max_fps {
            0 => 0,
            f => f.clamp(15, 240),
        };
        self.theme = self.theme.min(2);
        self.language = if (self.language as usize) < crate::lang::ALL.len() { self.language } else { 0 };
        c(&mut self.zoom_speed, 0.2, 4.0, 1.0);
        c(&mut self.rotate_speed, 0.2, 4.0, 1.0);
        c(&mut self.transition, 0.0, 2.0, 0.35);
        for rgb in [&mut self.top, &mut self.bottom, &mut self.edge, &mut self.select, &mut self.hover, &mut self.under, &mut self.fully, &mut self.over, &mut self.part] {
            rgb.iter_mut().for_each(|v| c(v, 0.0, 1.0, 0.5));
        }
        self.text = if self.text.is_finite() { self.text.clamp(0.5, 20.0) } else { 3.0 };
        self.units.decimals = self.units.decimals.min(8);
        self.units.angle_decimals = self.units.angle_decimals.min(8);
        self.recent = self.recent.clamp(5, 100);
        self.mesh_tol = if self.mesh_tol.is_finite() { self.mesh_tol.clamp(0.001, 5.0) } else { 0.05 };
        self
    }

    pub fn display(&self) -> DisplayStyle {
        match self.style {
            1 => DisplayStyle::Shaded,
            2 => DisplayStyle::Wireframe,
            3 => DisplayStyle::HiddenVisible,
            4 => DisplayStyle::HiddenRemoved,
            _ => DisplayStyle::ShadedEdges,
        }
    }
}

/// From now on, and for the next time.
pub fn set(p: Prefs) -> Result<(), String> {
    let p = p.sound();
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
    let Some(f) = path() else { return Ok(()) };
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let part = f.with_extension("part");
    std::fs::write(&part, serde_json::to_string_pretty(&p).unwrap_or_default()).and_then(|_| std::fs::rename(&part, &f)).map_err(|e| e.to_string())
}

fn color(c: Rgb) -> Color {
    Color::srgb(c[0], c[1], c[2])
}

/// Menu items: what is always in the view, in every document.
pub fn show_items(ui: &mut bevy_egui::egui::Ui, word: &str) {
    let mut p = get();
    use crate::icons::{Icon, menu_check};
    let a = menu_check(ui, &mut p.origin, Icon::Origin, &format!("{word}Origin")).changed();
    let b = menu_check(ui, &mut p.triad, Icon::CoordSys, &format!("{word}Reference Triad")).changed();
    let c = menu_check(ui, &mut p.floor_grid, Icon::Grid, &format!("{word}Floor Grid")).changed();
    let d = menu_check(ui, &mut p.view_cube, Icon::ViewCube, "View Cube").changed();
    if a || b || c || d {
        let _ = set(p);
    }
}

/// Section View: is what is cut away seen, and the cut hatched?
pub fn section_items(ui: &mut bevy_egui::egui::Ui) {
    let mut p = get();
    use crate::icons::{Badge, Icon, menu_check};
    let a = menu_check(ui, &mut p.section_rest, Icon::Badged(&Icon::Section, Badge::Eye), "Section: Part Cut Away").changed();
    let b = menu_check(ui, &mut p.section_hatch, Icon::Section, "Section: Hatching").changed();
    if a || b {
        let _ = set(p);
    }
}

/// The origin hides and shows from its row in the tree, too.
pub fn origin_menu(ui: &mut bevy_egui::egui::Ui) {
    let mut p = get();
    if crate::icons::menu_item(ui, if p.origin { "Hide" } else { "Show" }).clicked() {
        p.origin = !p.origin;
        let _ = set(p);
        ui.close();
    }
}

pub fn select() -> Color {
    color(get().select)
}
pub fn hover() -> Color {
    color(get().hover)
}
pub fn under() -> Color {
    color(get().under)
}
pub fn fully() -> Color {
    color(get().fully)
}
/// Dimensions in the sketch; lighter on the dark theme, unless chosen.
pub fn dims() -> Color {
    let c = get().dims;
    if c == DEFAULT.dims && crate::theme::dark() { Color::srgb(0.45, 0.82, 0.90) } else { color(c) }
}
pub fn over() -> Color {
    color(get().over)
}
pub fn edge() -> Color {
    color(get().edge)
}

/// What of it the 3D view consists of.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn apply(
    mut last: Local<Option<(Prefs, crate::perf::Tuning)>>,
    mut commands: Commands,
    mut gizmos: ResMut<GizmoConfigStore>,
    body: Query<&MeshMaterial3d<StandardMaterial>, With<crate::scene::BodyMesh>>,
    cams: Query<Entity, With<Camera>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut cad: ResMut<crate::state::Cad>,
) {
    let p = get();
    // What the performance profile asks for (Automatic may change it).
    let t = crate::perf::tuning(&p);
    if *last == Some((p, t)) {
        return;
    }
    let before = last.replace((p, t));
    let old = before.map(|o| o.1);
    mendy_kernel::set_image_quality(t.quality);
    mendy_kernel::set_large_quality(p.large_quality);
    mendy_kernel::set_cache_budget(t.cache);
    mendy_kernel::set_workers(crate::perf::workers(&t));
    let was = mendy_kernel::engine();
    mendy_kernel::set_engine(if p.kernel == 1 { mendy_kernel::Engine::Mendy } else { mendy_kernel::Engine::OpenCascade });
    // Another kernel: what is open is built anew with it.
    if old.is_some() && mendy_kernel::engine() != was {
        crate::assembly::forget_built(&mut cad);
        cad.needs_rebuild = true;
    }
    // Another Image Quality: what is shown is meshed again.
    if before.is_some_and(|(o, was)| was.quality != t.quality || o.large_quality != p.large_quality) {
        crate::assembly::forget_built(&mut cad);
        cad.needs_rebuild = true;
    }
    gizmos.config_mut::<DefaultGizmoConfigGroup>().0.line.width = p.edge_width;
    gizmos.config_mut::<crate::view_aids::FloorGrid>().0.line.width = 1.0;
    gizmos.config_mut::<crate::view_aids::FloorAxes>().0.line.width = 1.7;
    gizmos.config_mut::<crate::scene::Overlay>().0.line.width = p.sketch_width;
    gizmos.config_mut::<crate::scene::Dashed>().0.line.width = p.sketch_width * 0.75;
    gizmos.config_mut::<crate::scene::Behind>().0.line.width = p.sketch_width * 0.7;
    gizmos.config_mut::<crate::scene::BehindDashed>().0.line.width = p.sketch_width * 0.55;
    gizmos.config_mut::<crate::scene::Dims>().0.line.width = (p.sketch_width * 0.5).max(1.0);
    for m in &body {
        if let Some(mut m) = mats.get_mut(&m.0) {
            m.perceptual_roughness = 1.0 - p.shine.min(0.95);
        }
    }
    // Other numbers of samples are not possible everywhere. All cameras
    // alike: those drawing into the same window must agree (the UI's
    // otherwise wipes out the model).
    if old.is_none_or(|o| o.antialias != t.antialias) {
        for c in &cams {
            commands.entity(c).insert(if t.antialias { Msaa::Sample4 } else { Msaa::Off });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files() {
        let mut p = DEFAULT;
        p.zoom_speed = 2.0;
        p.units = mendy_document::units::SYSTEMS[3].2;
        assert_eq!(read(&serde_json::to_string(&p).unwrap()), p);
        // What is missing, wrong or unknown does not spoil the rest.
        let r = read(r#"{"zoom_speed": 3, "back": "Nonsense", "top": [1], "new": 5, "perspective": true, "edge_width": 900}"#);
        assert!((r.zoom_speed, r.back, r.top, r.perspective, r.edge_width) == (3.0, Back::Gradient, DEFAULT.top, true, 5.0), "{r:?}");
        assert_eq!(read("garbage"), DEFAULT);
        // First angle chosen before there was "by language".
        assert_eq!([r#"{"third_angle": false}"#, r#"{"third_angle": true}"#, r#"{"third_angle": false, "projection": 2}"#].map(|t| read(t).projection), [1, 0, 2]);
    }
}
