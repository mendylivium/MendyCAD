//! User profiles: the System Options under a name, so that several people at
//! one computer each have theirs.
//!
//! The options in use are always those of `preferences.json`; the profiles
//! are in a file beside it, with which of them is in use.

use bevy_egui::egui;
use serde_json::{Value, json};

use crate::prefs::{self, Prefs};
use crate::state::Cad;

pub const FIRST: &str = "Default";

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub prefs: Prefs,
    /// The plugin's theme chosen, when its theme is 2.
    pub custom: String,
}

/// All of them, never none, and the one in use.
#[derive(Clone, Debug, PartialEq)]
pub struct Profiles {
    pub list: Vec<Profile>,
    pub now: usize,
}

fn path() -> Option<std::path::PathBuf> {
    Some(crate::recent::dir()?.join("profiles.json"))
}

/// As they were kept, the one in use with the options as they are now.
pub fn load() -> Profiles {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    read(&text, prefs::get(), crate::theme::chosen())
}

fn read(text: &str, prefs: Prefs, custom: String) -> Profiles {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let mut list: Vec<Profile> = vec![];
    for x in v["profiles"].as_array().into_iter().flatten() {
        let name = x["name"].as_str().unwrap_or_default().trim().to_string();
        if !name.is_empty() && !list.iter().any(|p| same(&p.name, &name)) {
            list.push(Profile { name, prefs: prefs::read(&x["options"].to_string()), custom: x["theme"].as_str().unwrap_or_default().to_string() });
        }
    }
    let active = v["active"].as_str().unwrap_or(FIRST).trim();
    let now = list.iter().position(|p| same(&p.name, active)).unwrap_or_else(|| {
        list.insert(0, Profile { name: if active.is_empty() { FIRST } else { active }.to_string(), prefs, custom: String::new() });
        0
    });
    (list[now].prefs, list[now].custom) = (prefs, custom);
    Profiles { list, now }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl Profiles {
    pub fn active(&self) -> &Profile {
        &self.list[self.now]
    }

    /// What is wrong with a name; `but`: the profile it is for already.
    pub fn problem(&self, name: &str, but: Option<usize>) -> Option<&'static str> {
        let name = name.trim();
        if name.is_empty() {
            return Some("Type a name.");
        }
        if name.chars().count() > 40 {
            return Some("The name is too long.");
        }
        self.list.iter().enumerate().any(|(i, p)| Some(i) != but && same(&p.name, name)).then_some("There is a profile of this name.")
    }

    fn text(&self) -> String {
        let list: Vec<Value> = self.list.iter().map(|p| json!({ "name": p.name, "options": p.prefs, "theme": p.custom })).collect();
        serde_json::to_string_pretty(&json!({ "active": self.active().name, "profiles": list })).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(f) = path() else { return Ok(()) };
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let part = f.with_extension("part");
        std::fs::write(&part, self.text()).and_then(|_| std::fs::rename(&part, &f)).map_err(|e| e.to_string())
    }
}

/// Menu: the profiles, the one in use ticked.
pub fn menu(ui: &mut egui::Ui, cad: &mut Cad) {
    // The browser keeps no options to have several of.
    if crate::platform::WEB {
        return;
    }
    crate::icons::submenu(ui, crate::icons::Icon::User, "User Profile", |ui| {
        let all = load();
        for (i, p) in all.list.iter().enumerate() {
            if crate::icons::menu_toggle(ui, i == all.now, crate::icons::Icon::User, &p.name).clicked() {
                if i != all.now {
                    crate::prefs_ui::switch(cad, i);
                }
                ui.close();
            }
        }
        ui.separator();
        if crate::icons::menu_item(ui, "Manage Profiles...").clicked() {
            crate::prefs_ui::open(cad, crate::prefs_ui::Page::General);
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::DEFAULT;

    #[test]
    fn kept_and_read_again() {
        // Nothing kept yet: the options as they are, as Default.
        let mut mine = DEFAULT;
        mine.zoom_speed = 2.0;
        let mut all = read("", mine, String::new());
        assert_eq!((all.list.len(), all.active().name.as_str(), all.active().prefs), (1, FIRST, mine));
        let mut other = DEFAULT;
        other.theme = 1;
        all.list.push(Profile { name: "Ana".into(), prefs: other, custom: String::new() });
        all.now = 1;
        // The one in use has the options in use; the other its own.
        let mut newer = other;
        newer.edge_width = 3.0;
        let back = read(&all.text(), newer, "x".into());
        assert_eq!((back.now, back.list[0].prefs, back.list[1].prefs, back.list[1].custom.as_str()), (1, mine, newer, "x"));
        assert!(back.problem(" ana ", None).is_some() && back.problem("ANA", Some(1)).is_none() && back.problem(" ", None).is_some() && back.problem("Ben", None).is_none());
        // A file that is not whole.
        let odd = read(r#"{"active": "Ben", "profiles": [{"name": ""}, {"name": "Ana", "options": 5}, {"name": "ana"}]}"#, mine, String::new());
        assert_eq!(odd.list.iter().map(|p| (p.name.as_str(), p.prefs)).collect::<Vec<_>>(), [("Ben", mine), ("Ana", DEFAULT)]);
    }
}
