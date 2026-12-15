//! Color themes that plugins bring: JSON files named in `"themes"` of
//! plugin.json, colors only (no program runs for them). In Options ▸
//! General they are listed after Light and Dark.
//!
//! ```json
//! { "format": "mendy-theme/1", "name": "Ocean", "base": "dark",
//!   "colors": { "panel": "#16222e", "text": "#e3edf5", "accent": "#2bb0a6" },
//!   "viewport": { "top": "#0f1720", "bottom": "#22323f", "edges": "#000000" } }
//! ```
//!
//! `panel` is what the white of the panels becomes, `text` what black text
//! becomes; the grays between follow. `accent` takes the place of Mendy's
//! blue. `viewport`, if given, is the background and edges of the 3D view.

use std::path::{Component, Path};

use bevy_egui::egui::Color32;
use serde::Deserialize;

use crate::theme::Palette;

/// At most this many themes from one plugin, each at most this big.
pub const MOST: usize = 8;
pub const BIGGEST: u64 = 64 << 10;

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// `<plugin folder>/<name>`: how the choice is kept.
    pub id: String,
    pub name: String,
    pub plugin: String,
    pub palette: Palette,
    /// Background (gradient or plain), its top and bottom, and the edges.
    pub viewport: Option<(crate::prefs::Back, [f32; 3], [f32; 3], [f32; 3])>,
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    format: String,
    name: String,
    #[serde(default)]
    base: String,
    #[serde(default)]
    colors: Colors,
    viewport: Option<View>,
}

#[derive(Default, Deserialize)]
struct Colors {
    #[serde(default)]
    panel: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    accent: String,
}

#[derive(Deserialize)]
struct View {
    #[serde(default)]
    top: String,
    #[serde(default)]
    bottom: String,
    #[serde(default)]
    edges: String,
}

fn rgb(c: Color32) -> [f32; 3] {
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0]
}

/// One theme file's text, read.
pub fn parse(text: &str, key: &str, plugin: &str) -> Result<Theme, String> {
    let f: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if !f.format.is_empty() && f.format != "mendy-theme/1" {
        return Err(format!("its format is \"{}\", not mendy-theme/1", f.format));
    }
    if f.name.trim().is_empty() {
        return Err("it has no name".into());
    }
    let dark = match f.base.to_lowercase().as_str() {
        "dark" => true,
        "" | "light" => false,
        b => return Err(format!("its base is \"{b}\": light or dark")),
    };
    let color = |s: &str, what: &str| -> Result<Option<Color32>, String> {
        if s.trim().is_empty() {
            return Ok(None);
        }
        super::color_of(s).map(Some).ok_or_else(|| format!("its {what} color \"{s}\" is not #rrggbb"))
    };
    let (dp, di) = if dark { (Color32::from_rgb(36, 41, 49), Color32::from_rgb(232, 235, 240)) } else { (Color32::WHITE, Color32::BLACK) };
    let palette = Palette { panel: color(&f.colors.panel, "panel")?.unwrap_or(dp), ink: color(&f.colors.text, "text")?.unwrap_or(di), accent: color(&f.colors.accent, "accent")?, dark };
    let viewport = match &f.viewport {
        Some(v) => {
            let top = color(&v.top, "viewport top")?;
            let bottom = color(&v.bottom, "viewport bottom")?.or(top);
            let edges = color(&v.edges, "edges")?.unwrap_or(if dark { Color32::from_rgb(3, 3, 5) } else { Color32::from_rgb(13, 13, 20) });
            top.zip(bottom).map(|(t, b)| (if t == b { crate::prefs::Back::Plain } else { crate::prefs::Back::Gradient }, rgb(t), rgb(b), rgb(edges)))
        }
        None => None,
    };
    let name = f.name.trim().to_string();
    Ok(Theme { id: format!("{key}/{name}"), name, plugin: plugin.to_string(), palette, viewport })
}

/// The themes of a plugin's folder, and why any of them could not be read.
pub fn read(dir: &Path, key: &str, plugin: &str, files: &[String]) -> (Vec<Theme>, Vec<String>) {
    let (mut out, mut bad) = (vec![], vec![]);
    if files.len() > MOST {
        bad.push(format!("it has {} themes; at most {MOST} are read", files.len()));
    }
    for f in files.iter().take(MOST) {
        let rel = Path::new(f);
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            bad.push(format!("the theme {f} is outside its folder"));
            continue;
        }
        let path = dir.join(rel);
        match std::fs::metadata(&path) {
            Ok(m) if m.len() > BIGGEST => {
                bad.push(format!("the theme {f} is bigger than 64 KB"));
                continue;
            }
            Err(e) => {
                bad.push(format!("the theme {f}: {e}"));
                continue;
            }
            _ => {}
        }
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| parse(&t, key, plugin)) {
            Ok(t) if out.iter().any(|o: &Theme| o.id == t.id) => bad.push(format!("two themes are named {}", t.name)),
            Ok(t) => out.push(t),
            Err(e) => bad.push(format!("the theme {f}: {e}")),
        }
    }
    (out, bad)
}

/// All the plugins' themes.
pub fn all() -> Vec<Theme> {
    super::with_found(|f| f.themes.clone())
}

/// A theme by its id, if its plugin is still there.
pub fn get(id: &str) -> Option<Theme> {
    all().into_iter().find(|t| t.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_file_is_read() {
        let t = parse(r##"{"format":"mendy-theme/1","name":"Ocean","base":"dark","colors":{"panel":"#16222e","accent":"#2bb0a6"},"viewport":{"top":"#0f1720","bottom":"#22323f"}}"##, "ocean-pack", "Ocean Pack").unwrap();
        assert_eq!(t.id, "ocean-pack/Ocean");
        assert!(t.palette.dark);
        assert_eq!(t.palette.panel, Color32::from_rgb(0x16, 0x22, 0x2e));
        assert_eq!(t.palette.ink, Color32::from_rgb(232, 235, 240));
        assert_eq!(t.palette.accent, Some(Color32::from_rgb(0x2b, 0xb0, 0xa6)));
        let v = t.viewport.unwrap();
        assert_eq!(v.0, crate::prefs::Back::Gradient);
        assert!((v.1[0] - 15.0 / 255.0).abs() < 1e-6);
        assert!(parse(r#"{"name":"X","base":"blue"}"#, "k", "P").unwrap_err().contains("light or dark"));
        assert!(parse(r#"{"name":"X","colors":{"panel":"teal"}}"#, "k", "P").unwrap_err().contains("#rrggbb"));
        assert!(parse(r#"{"format":"other/2","name":"X"}"#, "k", "P").is_err());
        // Light by default, white panels and black text unless given.
        let l = parse(r#"{"name":"Paper"}"#, "k", "P").unwrap();
        assert!(!l.palette.dark && l.viewport.is_none());
    }

    #[test]
    fn themes_stay_in_their_folder_and_number() {
        let dir = std::env::temp_dir().join(format!("mendy-theme-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::write(dir.join("themes/a.json"), r#"{"name":"A"}"#).unwrap();
        std::fs::write(dir.join("themes/big.json"), format!(r#"{{"name":"Big","pad":"{}"}}"#, "x".repeat(70_000))).unwrap();
        let files: Vec<String> = ["themes/a.json", "../evil.json", "themes/big.json", "themes/none.json"].iter().map(|s| s.to_string()).collect();
        let (ok, bad) = read(&dir, "k", "P", &files);
        assert_eq!(ok.len(), 1);
        assert_eq!(bad.len(), 3, "{bad:?}");
        let many: Vec<String> = (0..10).map(|_| "themes/a.json".to_string()).collect();
        let (ok, bad) = read(&dir, "k", "P", &many);
        assert_eq!(ok.len(), 1);
        assert!(bad.iter().any(|b| b.contains("at most 8")) && bad.iter().any(|b| b.contains("two themes")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
