//! Which AI, and the key to it.

use bevy_egui::egui::{self, Color32};
use serde_json::{Value, json};

use super::api::{Kind, Way};
use super::chat;
use crate::state::Cad;

pub struct Provider {
    pub name: &'static str,
    id: &'static str,
    kind: Kind,
    url: &'static str,
    /// Where a key comes from.
    keys: &'static str,
    model: &'static str,
    models: &'static [&'static str],
}

pub const PROVIDERS: &[Provider] = &[
    Provider { name: "Claude (Anthropic)", id: "claude", kind: Kind::Claude, url: "https://api.anthropic.com/v1", keys: "https://platform.claude.com/settings/keys", model: "claude-opus-5-5", models: &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2"] },
    Provider { name: "ChatGPT (OpenAI)", id: "openai", kind: Kind::OpenAi, url: "https://api.openai.com/v1", keys: "https://platform.openai.com/api-keys", model: "", models: &[] },
    Provider { name: "Gemini (Google)", id: "gemini", kind: Kind::OpenAi, url: "https://generativelanguage.googleapis.com/v1beta/openai", keys: "https://aistudio.google.com/apikey", model: "", models: &[] },
    Provider { name: "OpenRouter", id: "openrouter", kind: Kind::OpenAi, url: "https://openrouter.ai/api/v1", keys: "https://openrouter.ai/keys", model: "", models: &[] },
    Provider { name: "Other (OpenAI-compatible, Ollama...)", id: "other", kind: Kind::OpenAi, url: "http://localhost:11434/v1", keys: "", model: "", models: &[] },
];

/// Kept in the user's own folder. No Debug: the keys must not get into a log.
#[derive(Clone, PartialEq)]
pub struct Settings {
    pub provider: usize,
    /// Of each provider.
    pub keys: Vec<String>,
    pub models: Vec<String>,
    pub url: String,
    pub effort: String,
    pub ask_first: bool,
    pub pictures: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            provider: 0,
            keys: vec![String::new(); PROVIDERS.len()],
            models: PROVIDERS.iter().map(|p| p.model.to_string()).collect(),
            url: PROVIDERS.last().unwrap().url.into(),
            effort: "medium".into(),
            ask_first: true,
            pictures: true,
        }
    }
}

impl Settings {
    fn path() -> Option<std::path::PathBuf> {
        Some(crate::recent::dir()?.join("assistant.json"))
    }

    pub fn load() -> Settings {
        let text = Self::path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Self::read(&serde_json::from_str(&text).unwrap_or_default())
    }

    pub(super) fn read(v: &Value) -> Settings {
        let mut s = Settings::default();
        if let Some(i) = PROVIDERS.iter().position(|p| v["provider"] == p.id) {
            s.provider = i;
        }
        for (i, p) in PROVIDERS.iter().enumerate() {
            if let Some(k) = v["keys"][p.id].as_str() {
                s.keys[i] = k.into();
            }
            if let Some(m) = v["models"][p.id].as_str() {
                s.models[i] = m.into();
            }
        }
        if let Some(u) = v["url"].as_str() {
            s.url = u.into();
        }
        if let Some(e) = v["effort"].as_str().filter(|e| ["low", "medium", "high"].contains(e)) {
            s.effort = e.into();
        }
        s.ask_first = v["ask_first"].as_bool().unwrap_or(true);
        s.pictures = v["pictures"].as_bool().unwrap_or(true);
        s
    }

    pub(super) fn write(&self) -> Value {
        let map = |l: &[String]| -> Value { PROVIDERS.iter().zip(l).filter(|x| !x.1.is_empty()).map(|(p, t)| (p.id.to_string(), json!(t))).collect::<serde_json::Map<_, _>>().into() };
        json!({ "provider": PROVIDERS[self.provider].id, "keys": map(&self.keys), "models": map(&self.models), "url": self.url, "effort": self.effort, "ask_first": self.ask_first, "pictures": self.pictures })
    }

    fn save(&self) -> Result<(), String> {
        let Some(p) = Self::path() else { return Ok(()) };
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        // Complete, or not at all.
        let part = p.with_extension("part");
        crate::mcp::write_private(&part, &serde_json::to_string_pretty(&self.write()).unwrap_or_default()).and_then(|_| std::fs::rename(&part, &p)).map_err(|e| e.to_string())
    }

    pub fn model(&self) -> &str {
        &self.models[self.provider]
    }

    fn custom(&self) -> bool {
        self.provider == PROVIDERS.len() - 1
    }

    /// Can it see pictures?
    pub(super) fn sees(&self) -> bool {
        self.pictures || !self.custom()
    }

    pub fn ready(&self) -> bool {
        (self.custom() || !self.keys[self.provider].trim().is_empty()) && !self.model().trim().is_empty()
    }

    /// Where to ask, and how.
    pub(super) fn way(&self) -> Result<Way, String> {
        let p = &PROVIDERS[self.provider];
        let key = self.keys[self.provider].trim().to_string();
        if key.is_empty() && !self.custom() {
            return Err(format!("There is no API key for {} yet. Put it in: Tools > AI Assistant Settings.", p.name));
        }
        if !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err("The API key has characters that keys do not have. Copy it again.".into());
        }
        let url = if self.custom() { self.url.trim().trim_end_matches('/').to_string() } else { p.url.to_string() };
        let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"].iter().any(|l| url.strip_prefix(l).is_some_and(|r| r.is_empty() || r.starts_with([':', '/'])));
        if !url.starts_with("https://") && !local && !(url.starts_with("http://") && key.is_empty()) {
            return Err("The address must begin with https://, or the key could be read on its way.".into());
        }
        if url.split("//").nth(1).is_some_and(|r| r.split('/').next().unwrap_or_default().contains('@')) {
            return Err("The address must not contain a user name.".into());
        }
        Ok(Way { kind: p.kind, url, key, model: self.model().trim().into(), effort: self.effort.clone(), ask_first: self.ask_first, pictures: self.sees() })
    }
}

/// What is being changed in the window, until OK.
#[derive(Clone, Default)]
struct Draft {
    s: Settings,
    show: bool,
    error: String,
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let id = egui::Id::new("ai_settings_draft");
    if !cad.ai_settings {
        return;
    }
    let mut d = ctx.data_mut(|m| m.get_temp::<Draft>(id)).unwrap_or_else(|| Draft { s: chat().settings().clone(), show: false, error: String::new() });
    let before = d.s.clone();
    let (mut open, mut ok, mut cancel) = (true, false, false);
    egui::Window::new("AI Assistant Settings").default_pos(egui::pos2(360.0, 160.0)).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.set_width(460.0);
        let p = &PROVIDERS[d.s.provider];
        let custom = d.s.custom();
        egui::Grid::new("ai_settings").num_columns(2).spacing([12.0, 8.0]).min_col_width(80.0).show(ui, |ui| {
            ui.label("Provider");
            egui::ComboBox::from_id_salt("ai_provider").width(340.0).selected_text(p.name).show_ui(ui, |ui| {
                for (i, p) in PROVIDERS.iter().enumerate() {
                    ui.selectable_value(&mut d.s.provider, i, p.name);
                }
            });
            ui.end_row();
            if custom {
                ui.label("Address");
                ui.add(egui::TextEdit::singleline(&mut d.s.url).desired_width(340.0));
                ui.end_row();
            }
            ui.label("API key");
            ui.horizontal(|ui| {
                let i = d.s.provider;
                let hint = if custom { "Only if it wants one" } else { "Paste the key here" };
                ui.add(egui::TextEdit::singleline(&mut d.s.keys[i]).password(!d.show).hint_text(hint).desired_width(270.0));
                ui.checkbox(&mut d.show, "Show");
            });
            ui.end_row();
            if !p.keys.is_empty() {
                ui.label("");
                ui.hyperlink_to(format!("Get a key: {}", p.keys.trim_start_matches("https://")), p.keys);
                ui.end_row();
            }
            ui.label("Model");
            ui.horizontal(|ui| {
                let i = d.s.provider;
                let found = chat().models.clone();
                let list: Vec<String> = match &found {
                    Some(Ok(l)) if !l.is_empty() => l.clone(),
                    _ => p.models.iter().map(|m| m.to_string()).collect(),
                };
                ui.add(egui::TextEdit::singleline(&mut d.s.models[i]).hint_text("Name of the model").desired_width(194.0));
                egui::ComboBox::from_id_salt("ai_model").width(24.0).selected_text("").show_ui(ui, |ui| {
                    ui.set_min_width(260.0);
                    if list.is_empty() {
                        ui.label("Press Load models first.");
                    }
                    for m in list {
                        if ui.selectable_label(d.s.models[i] == m, &m).clicked() {
                            d.s.models[i] = m;
                        }
                    }
                });
                if ui.button("Load models").on_hover_text("Ask the provider which models there are. This also shows whether the key works.").clicked() {
                    let mut c = chat();
                    let old = c.settings().clone();
                    c.settings = Some(d.s.clone());
                    c.ask_models();
                    c.settings = Some(old);
                }
            });
            ui.end_row();
            if p.kind == Kind::Claude {
                ui.label("Effort");
                ui.horizontal(|ui| {
                    for (e, t) in [("low", "Low"), ("medium", "Normal"), ("high", "High")] {
                        ui.radio_value(&mut d.s.effort, e.to_string(), t);
                    }
                    ui.label(egui::RichText::new("Higher is better, but slower and costs more.").weak());
                });
                ui.end_row();
            }
        });
        let (asked, state) = {
            let c = chat();
            (c.asking_models > 0, c.models.clone())
        };
        match (asked, state) {
            (true, Some(Ok(l))) => {
                ui.colored_label(Color32::from_rgb(20, 130, 60), format!("The connection works: {} models.", l.len()));
            }
            (true, Some(Err(e))) => {
                ui.add(egui::Label::new(egui::RichText::new(e).color(Color32::from_rgb(190, 0, 0))).wrap());
            }
            (true, None) => {
                ui.label("Asking the provider...");
            }
            _ => {}
        }
        ui.separator();
        ui.checkbox(&mut d.s.ask_first, "Ask me before it saves, exports or opens files");
        if custom {
            ui.checkbox(&mut d.s.pictures, "This model understands pictures");
        }
        ui.add(egui::Label::new(egui::RichText::new("What you write, and data and pictures of the open document, are sent to this provider, who charges you for it. The key is kept on this computer, in a file that only your account can read, and goes to this provider only.").weak()).wrap());
        if !d.error.is_empty() {
            ui.colored_label(Color32::from_rgb(190, 0, 0), &d.error);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ok = ui.add(egui::Button::new("OK").min_size(egui::vec2(76.0, 24.0))).clicked();
            cancel = ui.add(egui::Button::new("Cancel").min_size(egui::vec2(76.0, 24.0))).clicked();
        });
    });
    if d.s.provider != before.provider {
        let mut c = chat();
        c.models = None;
        c.asking_models = 0;
    }
    if ok {
        d.error = match d.s.way().and_then(|_| if d.s.ready() { Ok(()) } else { Err("Choose a model: press Load models, then the arrow.".into()) }).and_then(|_| d.s.save()) {
            Ok(()) => String::new(),
            Err(e) => e,
        };
        if d.error.is_empty() {
            chat().settings = Some(d.s.clone());
            cad.ai_open = true;
        }
    }
    if ok && d.error.is_empty() || cancel || !open {
        cad.ai_settings = false;
        chat().asking_models = 0;
        ctx.data_mut(|m| m.remove_temp::<Draft>(id));
    } else {
        ctx.data_mut(|m| m.insert_temp(id, d));
    }
}
