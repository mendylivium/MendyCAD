//! Which AI, and the key to it.

use bevy_egui::egui::{self, Color32};
use serde_json::{Value, json};

use super::api::{Kind, Model, Way};
use super::chat;
use crate::state::Cad;

pub struct Provider {
    pub name: &'static str,
    pub id: &'static str,
    kind: Kind,
    url: &'static str,
    /// Where a key comes from.
    keys: &'static str,
    model: &'static str,
    models: &'static [&'static str],
}

pub const PROVIDERS: &[Provider] = &[
    // The user's own Claude Code, over ACP: no key, their subscription.
    Provider { name: "Claude Code (your Claude subscription)", id: "claude-code", kind: Kind::Claude, url: "", keys: "", model: "", models: &[] },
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
    /// The compact tools, for fewer tokens (see `mcp::tools::COMPACT`).
    pub light: bool,
    /// The coding agent (`agent::KNOWN`, or "custom"), and the command of a
    /// custom one.
    pub agent_id: String,
    pub agent_cmd: String,
    /// The model last chosen for each agent.
    pub agent_models: std::collections::HashMap<String, String>,
    /// The effort chosen for each coding agent ("low"... "max").
    pub agent_efforts: std::collections::HashMap<String, String>,
    /// How freely each provider or agent may act (`super::ASK`, `EDITS`,
    /// `ALL`); missing ones as `ask_first` says.
    pub approvals: std::collections::HashMap<String, u8>,
    /// Commands always allowed, as `who:command`.
    pub always: Vec<String>,
    /// Assistants to choose from in the panel, in the order of fallback.
    pub profiles: Vec<Profile>,
    /// The one of them in use, if it is one of them.
    pub active: Option<usize>,
    /// If the one in use fails before it answers, the next takes over.
    pub fallback: bool,
    /// The AI's pointer: for the chat, for other programs, how fast
    /// (1 to 5; 0: at once, without a show), and whether the view follows.
    pub pointer: bool,
    pub pointer_outside: bool,
    pub pointer_speed: u8,
    pub follow: bool,
}

/// An assistant to choose: a provider and its model, or a coding agent.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub provider: String,
    pub model: String,
    pub agent: String,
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
            light: true,
            agent_id: "claude".into(),
            agent_cmd: super::agent::DEFAULT_COMMAND.into(),
            agent_models: Default::default(),
            agent_efforts: Default::default(),
            approvals: Default::default(),
            always: vec![],
            profiles: vec![],
            active: None,
            fallback: true,
            pointer: true,
            pointer_outside: false,
            pointer_speed: 2,
            follow: true,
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
        s.light = v["light"].as_bool().unwrap_or(true);
        if let Some(c) = v["agent_cmd"].as_str().filter(|c| !c.trim().is_empty()) {
            s.agent_cmd = c.into();
        }
        if let Some(a) = v["agent_id"].as_str().filter(|a| *a == "custom" || super::agent::KNOWN.iter().any(|k| k.id == *a)) {
            s.agent_id = a.into();
        }
        for (k, m) in v["agent_models"].as_object().into_iter().flatten() {
            if let Some(m) = m.as_str() {
                s.agent_models.insert(k.clone(), m.into());
            }
        }
        for (k, e) in v["agent_efforts"].as_object().into_iter().flatten() {
            if let Some(e) = e.as_str() {
                s.agent_efforts.insert(k.clone(), e.into());
            }
        }
        for (k, n) in v["approvals"].as_object().into_iter().flatten() {
            if let Some(n) = n.as_u64().filter(|n| *n <= 2) {
                s.approvals.insert(k.clone(), n as u8);
            }
        }
        s.always = v["always"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        s.profiles = v["profiles"].as_array().into_iter().flatten().filter_map(|p| Some(Profile { provider: p["provider"].as_str().filter(|id| PROVIDERS.iter().any(|x| x.id == *id))?.into(), model: p["model"].as_str().unwrap_or_default().into(), agent: p["agent"].as_str().unwrap_or("claude").into() })).collect();
        s.active = v["active"].as_u64().map(|n| n as usize).filter(|n| *n < s.profiles.len());
        s.fallback = v["fallback"].as_bool().unwrap_or(true);
        s.pointer = v["pointer"].as_bool().unwrap_or(true);
        s.pointer_outside = v["pointer_outside"].as_bool().unwrap_or(false);
        s.pointer_speed = v["pointer_speed"].as_u64().filter(|n| *n <= 5).unwrap_or(2) as u8;
        s.follow = v["follow"].as_bool().unwrap_or(true);
        s
    }

    pub(super) fn write(&self) -> Value {
        let map = |l: &[String]| -> Value { PROVIDERS.iter().zip(l).filter(|x| !x.1.is_empty()).map(|(p, t)| (p.id.to_string(), json!(t))).collect::<serde_json::Map<_, _>>().into() };
        json!({ "provider": PROVIDERS[self.provider].id, "keys": map(&self.keys), "models": map(&self.models), "url": self.url, "effort": self.effort, "ask_first": self.ask_first, "pictures": self.pictures, "light": self.light, "agent_cmd": self.agent_cmd, "agent_id": self.agent_id, "agent_models": self.agent_models, "agent_efforts": self.agent_efforts, "approvals": self.approvals, "always": self.always, "profiles": self.profiles.iter().map(|p| json!({ "provider": p.provider, "model": p.model, "agent": p.agent })).collect::<Vec<_>>(), "active": self.active, "fallback": self.fallback, "pointer": self.pointer, "pointer_outside": self.pointer_outside, "pointer_speed": self.pointer_speed, "follow": self.follow })
    }

    pub(super) fn save(&self) -> Result<(), String> {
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

    /// The assistant in use, as one for the list.
    pub fn current_profile(&self) -> Profile {
        Profile { provider: PROVIDERS[self.provider].id.into(), model: self.model().to_string(), agent: self.agent_id.clone() }
    }

    /// Use assistant `i` of the list.
    pub fn apply_profile(&mut self, i: usize) {
        let Some(p) = self.profiles.get(i).cloned() else { return };
        if let Some(k) = PROVIDERS.iter().position(|x| x.id == p.provider) {
            self.provider = k;
            if !p.model.is_empty() {
                self.models[k] = p.model.clone();
            }
        }
        self.agent_id = p.agent.clone();
        self.active = Some(i);
    }

    /// How assistant `i` is shown: "Claude Code", "Gemini (Google) · gemini-2.5".
    pub fn profile_name(&self, i: usize) -> String {
        let Some(p) = self.profiles.get(i) else { return String::new() };
        if p.provider == "claude-code" {
            return super::agent::KNOWN.iter().find(|k| k.id == p.agent).map_or_else(|| "Agent (own command)".to_string(), |k| k.name.to_string());
        }
        let name = PROVIDERS.iter().find(|x| x.id == p.provider).map_or("?", |x| x.name);
        if p.model.is_empty() { name.to_string() } else { format!("{name} · {}", p.model) }
    }

    /// Is Claude Code what answers?
    pub fn agent(&self) -> bool {
        PROVIDERS[self.provider].id == "claude-code"
    }

    pub fn agent_command(&self) -> String {
        if self.agent_id == "custom" {
            return if self.agent_cmd.trim().is_empty() { super::agent::DEFAULT_COMMAND.into() } else { self.agent_cmd.trim().into() };
        }
        super::agent::command_of(&self.agent_id).unwrap_or_else(|| super::agent::plain_command(&self.agent_id))
    }

    /// Whose approval mode and always-allowed commands apply now.
    pub fn who(&self) -> String {
        if self.agent() { self.agent_id.clone() } else { PROVIDERS[self.provider].id.to_string() }
    }

    /// How freely `who` may act.
    pub fn approval_of(&self, who: &str) -> u8 {
        self.approvals.get(who).copied().unwrap_or(if self.ask_first { super::EDITS } else { super::ALL })
    }

    pub fn ready(&self) -> bool {
        if self.agent() {
            return true;
        }
        (self.custom() || !self.keys[self.provider].trim().is_empty()) && !self.model().trim().is_empty()
    }

    /// Where to ask, and how.
    pub(super) fn way(&self) -> Result<Way, String> {
        let p = &PROVIDERS[self.provider];
        if self.agent() {
            return Err("Claude Code has no models to load here: it uses the model of your Claude Code.".into());
        }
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
        Ok(Way { kind: p.kind, url, key, model: self.model().trim().into(), effort: self.effort.clone(), approval: self.approval_of(p.id), who: p.id.to_string(), pictures: self.sees(), light: self.light })
    }
}

/// What is being changed in the window, until OK.
#[derive(Clone, Default)]
struct Draft {
    s: Settings,
    show: bool,
    error: String,
    pick: Pick,
}

/// The list below the model's name.
#[derive(Clone, Default)]
struct Pick {
    open: bool,
    /// Something was typed since: only what fits is listed.
    typed: bool,
    at: usize,
}

fn chat_idle() -> bool {
    chat().asking_models == 0
}

/// Those that have every word in their name, in any order.
pub(super) fn fitting<'a>(list: &'a [Model], text: &str) -> Vec<&'a Model> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(String::from).collect();
    let hit = |m: &&Model| {
        let id = m.id.to_lowercase();
        words.iter().all(|w| id.contains(w) || (w == "free" && m.free))
    };
    let mut v: Vec<&Model> = list.iter().filter(hit).collect();
    // What begins like it comes first.
    v.sort_by_key(|m| !words.first().is_some_and(|w| m.id.to_lowercase().starts_with(w.as_str())));
    v
}

/// A text box with an arrow, and a list below it that what is typed filters.
/// Was the list just opened?
fn model_box(ui: &mut egui::Ui, text: &mut String, list: &[Model], pick: &mut Pick) -> bool {
    use egui::{Align2, FontId, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
    let was = pick.open;
    let (rect, _) = ui.allocate_exact_size(vec2(246.0, 24.0), Sense::hover());
    let line = if pick.open { Color32::from_rgb(0, 102, 204) } else { Color32::from_rgb(150, 154, 162) };
    ui.painter().rect(rect, 2.0, Color32::WHITE, Stroke::new(1.0, line), StrokeKind::Inside);
    let arrow = Rect::from_min_max(pos2(rect.right() - 24.0, rect.top()), rect.max);
    let field = Rect::from_min_max(rect.min + vec2(5.0, 1.0), pos2(arrow.left() - 2.0, rect.bottom() - 1.0));
    let id = egui::Id::new("ai_model_text");
    // Keys of the list, before the text box gets them.
    let mut chosen = None;
    let fit = fitting(list, if pick.typed { text.as_str() } else { "" });
    if pick.open && ui.memory(|m| m.has_focus(id)) {
        let key = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if key(Key::ArrowDown) {
            pick.at = (pick.at + 1).min(fit.len().saturating_sub(1));
        }
        if key(Key::ArrowUp) {
            pick.at = pick.at.saturating_sub(1);
        }
        if key(Key::Enter) {
            chosen = fit.get(pick.at).map(|m| m.id.clone());
            pick.open = false;
        }
        if key(Key::Escape) {
            pick.open = false;
        }
    }
    // `put` would move what comes next.
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(field).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let r = inner.add_sized(field.size(), egui::TextEdit::singleline(text).id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).vertical_align(egui::Align::Center).hint_text("Type to search").desired_width(field.width()));
    if r.changed() {
        (pick.open, pick.typed, pick.at) = (true, true, 0);
    } else if r.gained_focus() || r.clicked() {
        pick.open = true;
    }
    let a = ui.interact(arrow, id.with("arrow"), Sense::click());
    if a.hovered() {
        ui.painter().rect_filled(arrow.shrink(1.0), 1.0, Color32::from_rgb(222, 235, 250));
    }
    ui.painter().vline(arrow.left(), arrow.y_range().shrink(1.0), Stroke::new(1.0, Color32::from_rgb(205, 208, 214)));
    let c = arrow.center();
    ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-4.5, -2.5), c + vec2(4.5, -2.5), c + vec2(0.0, 3.0)], Color32::from_rgb(70, 78, 92), Stroke::NONE));
    if a.clicked() {
        pick.open = !pick.open;
        r.request_focus();
    }
    if pick.open && !was {
        // All of them at first, at the one there is.
        if !r.changed() {
            pick.typed = false;
            pick.at = list.iter().position(|m| m.id == *text).unwrap_or(0);
        }
        ui.ctx().data_mut(|d| d.insert_temp(id.with("go"), true));
    }
    let fit = fitting(list, if pick.typed { text.as_str() } else { "" });
    pick.at = pick.at.min(fit.len().saturating_sub(1));
    if pick.open {
        const ROW: f32 = 22.0;
        let h = (fit.len().clamp(1, 9) as f32) * ROW;
        let screen = ui.ctx().content_rect();
        let below = rect.bottom() + h + 10.0 < screen.bottom();
        let pos = if below { rect.left_bottom() } else { rect.left_top() - vec2(0.0, h + 8.0) };
        let moved = ui.ctx().data_mut(|d| d.remove_temp::<bool>(id.with("go"))).unwrap_or(false) || ui.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp)) || r.changed();
        let shown = egui::Area::new(id.with("list")).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, Color32::from_rgb(0, 102, 204))).inner_margin(egui::Margin::same(2)).shadow(ui.style().visuals.popup_shadow).show(ui, |ui| {
                ui.set_width(rect.width() + 110.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                if fit.is_empty() {
                    ui.label(egui::RichText::new(if list.is_empty() { "Press Load models to see which there are." } else { "No model has a name like this." }).weak());
                    return;
                }
                let at = (pick.at as f32 - 4.0).max(0.0) * ROW;
                let mut area = egui::ScrollArea::vertical().id_salt("ai_models").max_height(h).min_scrolled_height(h).auto_shrink([false, true]);
                if moved {
                    area = area.vertical_scroll_offset(at);
                }
                area.show_rows(ui, ROW, fit.len(), |ui, rows| {
                    for n in rows {
                        let m = fit[n];
                        let (q, s) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                        let fill = if n == pick.at { Color32::from_rgb(204, 228, 247) } else if s.hovered() { Color32::from_rgb(229, 241, 251) } else { Color32::TRANSPARENT };
                        ui.painter().rect_filled(q, 0.0, fill);
                        let mut tags = String::new();
                        if m.free {
                            tags += "free";
                        }
                        if m.sees == Some(false) {
                            tags += if m.free { ", no pictures" } else { "no pictures" };
                        }
                        let g = ui.painter().layout_no_wrap(tags, FontId::proportional(11.0), Color32::from_rgb(120, 125, 135));
                        let w = g.size().x;
                        ui.painter().galley(pos2(q.right() - w - 12.0, q.center().y - g.size().y / 2.0), g, Color32::GRAY);
                        let p = ui.painter_at(Rect::from_min_max(q.min, pos2(q.right() - w - 18.0, q.bottom())));
                        p.text(pos2(q.left() + 5.0, q.center().y), Align2::LEFT_CENTER, &m.id, FontId::proportional(12.5), Color32::from_rgb(20, 22, 26));
                        if s.clicked() {
                            chosen = Some(m.id.clone());
                        }
                    }
                });
            });
        });
        let outside = ui.input(|i| i.pointer.any_pressed()) && ui.ctx().pointer_latest_pos().is_some_and(|p| !rect.contains(p) && !shown.response.rect.contains(p));
        pick.open &= !outside;
    }
    if let Some(m) = chosen {
        *text = m;
        (pick.open, pick.typed) = (false, false);
    }
    pick.open && !was
}

/// The Add or Edit Assistant dialog: which row it is for (None: a new one).
#[derive(Clone, Default)]
struct Editing {
    at: Option<usize>,
    d: Draft,
}

/// Status of an assistant, in a few words.
fn status_of(s: &Settings, p: &Profile) -> String {
    if p.provider == "claude-code" {
        super::agent::look(false);
        return match super::agent::found().and_then(|l| l.into_iter().find(|f| f.id == p.agent)) {
            None if p.agent == "custom" => "Own command".into(),
            None => "Looking...".into(),
            Some(f) => match (&f.path, &f.version) {
                (Some(_), Ok(v)) if !v.is_empty() => format!("Installed {v}"),
                (Some(_), Ok(_)) => "Installed".into(),
                (Some(_), Err(_)) => "Does not start".into(),
                (None, _) => "Not installed".into(),
            },
        };
    }
    let Some(k) = PROVIDERS.iter().position(|x| x.id == p.provider) else { return String::new() };
    if k == PROVIDERS.len() - 1 {
        "Local or own address".into()
    } else if s.keys[k].trim().is_empty() {
        "No API key".into()
    } else {
        "API key set".into()
    }
}

/// AI Assistant Settings: a table of the assistants, and Add.
pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.ai_settings {
        return;
    }
    let list_id = egui::Id::new("ai_settings_list");
    let edit_id = egui::Id::new("ai_settings_edit");
    let mut s = ctx.data_mut(|m| m.get_temp::<Settings>(list_id)).unwrap_or_else(|| {
        let mut s = chat().settings().clone();
        // Settings of before the list: the one set up is the first.
        if s.profiles.is_empty() && s.ready() {
            s.profiles.push(s.current_profile());
            s.active = Some(0);
        }
        s
    });
    let mut editing: Option<Editing> = ctx.data_mut(|m| m.get_temp::<Editing>(edit_id));
    let (mut open, mut done, mut cancel) = (true, false, false);
    let mut action: Option<(usize, &str)> = None;
    let mut add = false;
    let busy = editing.is_some();
    egui::Window::new("AI Assistant Settings").default_pos(egui::pos2(300.0, 150.0)).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.set_width(640.0);
        ui.add_enabled_ui(!busy, |ui| {
            ui.add(egui::Label::new(egui::RichText::new("The assistants you use. The one in use answers in the chat; if it fails before it answers (not signed in, no internet, out of quota), the next one down takes the message.").weak()).wrap());
            ui.add_space(6.0);
            egui::Frame::new().stroke(egui::Stroke::new(1.0, Color32::from_rgb(205, 208, 214))).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                egui::Grid::new("ai_assistants").striped(true).num_columns(6).spacing([14.0, 6.0]).min_col_width(20.0).show(ui, |ui| {
                    for h in ["Use", "Assistant", "Model", "Status", "Permissions", ""] {
                        ui.label(egui::RichText::new(h).strong());
                    }
                    ui.end_row();
                    let names = ["Ask", "Edits", "All"];
                    for i in 0..s.profiles.len() {
                        let p = s.profiles[i].clone();
                        let on = s.active == Some(i);
                        if ui.radio(on, "").on_hover_text("Use this one in the chat").clicked() {
                            action = Some((i, "use"));
                        }
                        ui.label(if on { egui::RichText::new(s.profile_name(i)).strong() } else { egui::RichText::new(s.profile_name(i)) });
                        let model = if p.provider == "claude-code" { s.agent_models.get(&p.agent).cloned().unwrap_or_else(|| "its own".into()) } else { p.model.clone() };
                        ui.label(if model.is_empty() { "-".to_string() } else { model });
                        let st = status_of(&s, &p);
                        let bad = st.starts_with("No") || st.starts_with("Not") || st.starts_with("Does");
                        ui.label(egui::RichText::new(st).color(if bad { Color32::from_rgb(180, 60, 0) } else { Color32::from_rgb(20, 120, 60) }));
                        let who = if p.provider == "claude-code" { p.agent.clone() } else { p.provider.clone() };
                        ui.label(names[s.approval_of(&who).min(2) as usize]);
                        ui.horizontal(|ui| {
                            if ui.small_button("Edit").clicked() {
                                action = Some((i, "edit"));
                            }
                            if ui.add_enabled(i > 0, egui::Button::new("Up").small()).clicked() {
                                action = Some((i, "up"));
                            }
                            if ui.add_enabled(i + 1 < s.profiles.len(), egui::Button::new("Down").small()).clicked() {
                                action = Some((i, "down"));
                            }
                            if ui.small_button("Remove").clicked() {
                                action = Some((i, "remove"));
                            }
                        });
                        ui.end_row();
                    }
                });
                if s.profiles.is_empty() {
                    ui.label(egui::RichText::new("No assistant yet. Add one: Claude Code with your Claude subscription, or one with an API key.").weak());
                }
            });
            ui.add_space(6.0);
            add = ui.add(egui::Button::new(egui::RichText::new("+ Add Assistant").strong()).min_size(egui::vec2(140.0, 26.0))).clicked();
            ui.separator();
            ui.checkbox(&mut s.fallback, "If the one in use fails, use the next one (fallback)");
            ui.checkbox(&mut s.light, "Compact tools for API assistants: fewer tokens").on_hover_text("A few tools are sent whole; the others are commands the AI looks up when it needs them, and runs several at once with batch. Each request is much smaller.");
            ui.checkbox(&mut s.pointer, "Show the AI's own pointer while it works").on_hover_text("It goes to the commands and the places the AI uses, and sketches are drawn line by line. It never moves your mouse.");
            ui.add_enabled_ui(s.pointer, |ui| {
                ui.checkbox(&mut s.pointer_outside, "Also for other AI programs");
                ui.horizontal(|ui| {
                    ui.label("Speed of the pointer:");
                    egui::ComboBox::from_id_salt("ai_pointer_speed").width(90.0).selected_text(super::pointer::speed_name(s.pointer_speed)).show_ui(ui, |ui| {
                        for n in super::pointer::SPEEDS {
                            ui.selectable_value(&mut s.pointer_speed, n, super::pointer::speed_name(n));
                        }
                    });
                });
            });
            ui.add(egui::Label::new(egui::RichText::new("What you write, and data and pictures of the open document, go to the assistant in use. API keys are kept on this computer, in a file only your account can read.").weak()).wrap());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                done = ui.add(egui::Button::new("OK").min_size(egui::vec2(76.0, 24.0))).clicked();
                cancel = ui.add(egui::Button::new("Cancel").min_size(egui::vec2(76.0, 24.0))).clicked();
            });
        });
    });
    match action {
        Some((i, "use")) => s.apply_profile(i),
        Some((i, "remove")) => {
            s.profiles.remove(i);
            s.active = s.active.and_then(|a| if a == i { None } else if a > i { Some(a - 1) } else { Some(a) });
        }
        Some((i, dir @ ("up" | "down"))) => {
            let j = if dir == "up" { i - 1 } else { i + 1 };
            s.profiles.swap(i, j);
            s.active = s.active.map(|a| if a == i { j } else if a == j { i } else { a });
        }
        Some((i, _)) => {
            let mut d = s.clone();
            d.apply_profile(i);
            editing = Some(Editing { at: Some(i), d: Draft { s: d, show: false, error: String::new(), pick: Pick::default() } });
            chat().models = None;
        }
        None => {}
    }
    if add {
        let mut d = s.clone();
        // A new one starts as Claude Code if that is not in the list yet.
        d.provider = if s.profiles.iter().any(|p| p.provider == "claude-code") { 1 } else { 0 };
        editing = Some(Editing { at: None, d: Draft { s: d, show: false, error: String::new(), pick: Pick::default() } });
        chat().models = None;
    }
    if let Some(mut e) = editing.take() {
        let (ok, close) = assistant_dialog(ctx, &mut e);
        if ok {
            let this = e.d.s.current_profile();
            if s.profiles.iter().enumerate().any(|(k, p)| *p == this && Some(k) != e.at) {
                e.d.error = "This assistant is in the list already.".into();
                editing = Some(e);
            } else {
                // What the dialog set for the providers and agents, kept.
                let first = s.profiles.is_empty();
                let keep = s.clone();
                s = Settings { profiles: keep.profiles, active: keep.active, fallback: keep.fallback, light: keep.light, pointer: keep.pointer, pointer_outside: keep.pointer_outside, pointer_speed: keep.pointer_speed, follow: keep.follow, ..e.d.s.clone() };
                let at = match e.at {
                    Some(i) => {
                        s.profiles[i] = this;
                        i
                    }
                    None => {
                        s.profiles.push(this);
                        s.profiles.len() - 1
                    }
                };
                if first || e.at.is_some() && s.active == e.at {
                    s.apply_profile(at);
                } else if let Some(a) = s.active {
                    s.apply_profile(a);
                }
            }
        } else if !close {
            editing = Some(e);
        }
    }
    if done {
        if let Some(a) = s.active {
            s.apply_profile(a);
        }
        match s.save() {
            Ok(()) => {
                chat().settings = Some(s.clone());
                cad.ai_open = true;
            }
            Err(e) => cad.set_status(format!("The AI settings could not be saved: {e}")),
        }
    }
    if done || cancel || !open {
        cad.ai_settings = false;
        chat().asking_models = 0;
        ctx.data_mut(|m| {
            m.remove_temp::<Settings>(list_id);
            m.remove_temp::<Editing>(edit_id);
        });
    } else {
        ctx.data_mut(|m| {
            m.insert_temp(list_id, s);
            match editing {
                Some(e) => {
                    m.insert_temp(edit_id, e);
                }
                None => {
                    m.remove_temp::<Editing>(edit_id);
                }
            }
        });
    }
}

/// The dialog for one assistant: a provider and its key and model, or a
/// coding agent; its permissions. Returns (OK and it is ready, closed).
fn assistant_dialog(ctx: &egui::Context, e: &mut Editing) -> (bool, bool) {
    let d = &mut e.d;
    let before = d.s.clone();
    let (mut open, mut ok, mut cancel, mut load) = (true, false, false, false);
    let title = if e.at.is_some() { "Edit Assistant" } else { "Add Assistant" };
    egui::Window::new(title).id(egui::Id::new("ai_assistant_dialog")).order(egui::Order::Foreground).default_pos(egui::pos2(380.0, 220.0)).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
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
            if d.s.agent() {
                super::agent::look(false);
                let found = super::agent::found();
                let state = |id: &str| -> String {
                    match found.as_ref().map(|l| l.iter().find(|f| f.id == id).cloned()) {
                        None => "looking...".into(),
                        Some(Some(f)) => match (&f.path, &f.version) {
                            (Some(_), Ok(v)) if !v.is_empty() => format!("installed, {v}"),
                            (Some(_), Ok(_)) => "installed".into(),
                            (Some(_), Err(e)) => e.clone(),
                            (None, _) => "not installed".into(),
                        },
                        Some(None) => String::new(),
                    }
                };
                ui.label("Agent");
                ui.horizontal(|ui| {
                    let shown = super::agent::KNOWN.iter().find(|k| k.id == d.s.agent_id).map_or("Other (a command of your own)", |k| k.name);
                    egui::ComboBox::from_id_salt("ai_agent").width(260.0).selected_text(shown).show_ui(ui, |ui| {
                        for k in super::agent::KNOWN {
                            ui.selectable_value(&mut d.s.agent_id, k.id.to_string(), format!("{}   ({})", k.name, state(k.id)));
                        }
                        ui.selectable_value(&mut d.s.agent_id, "custom".to_string(), "Other (a command of your own)");
                    });
                    if ui.button("Refresh").on_hover_text("Look again for the installed agents").clicked() {
                        super::agent::look(true);
                    }
                });
                ui.end_row();
                ui.label("");
                ui.vertical(|ui| {
                    if d.s.agent_id == "custom" {
                        ui.add(egui::TextEdit::singleline(&mut d.s.agent_cmd).desired_width(340.0).hint_text("a program that speaks ACP, with its arguments"));
                    } else if let Some(k) = super::agent::KNOWN.iter().find(|k| k.id == d.s.agent_id) {
                        ui.label(egui::RichText::new(format!("{}: {}", k.name, state(k.id))).weak());
                        let missing = found.as_ref().and_then(|l| l.iter().find(|f| f.id == k.id)).is_some_and(|f| f.path.is_none());
                        if missing {
                            ui.add(egui::Label::new(egui::RichText::new("Install it once, in a terminal, then press Refresh:").weak()).wrap());
                            ui.horizontal(|ui| {
                                ui.code(k.install);
                                if ui.small_button("Copy").clicked() {
                                    ui.ctx().copy_text(k.install.into());
                                }
                            });
                        }
                    }
                    ui.add(egui::Label::new(egui::RichText::new("It runs on this computer, signed in to your own account with it: no API key here, and its model and limits are those of your plan. Not signed in? Run it once in a terminal and sign in.").weak()).wrap());
                });
                ui.end_row();
            }
            if custom {
                ui.label("Address");
                ui.add(egui::TextEdit::singleline(&mut d.s.url).desired_width(340.0));
                ui.end_row();
            }
            if !d.s.agent() {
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
                let list = match chat().models.clone() {
                    Some(Ok(l)) if !l.is_empty() => l,
                    _ => p.models.iter().map(|m| Model { id: m.to_string(), ..Default::default() }).collect(),
                };
                let mut text = std::mem::take(&mut d.s.models[i]);
                let opened = model_box(ui, &mut text, &list, &mut d.pick);
                d.s.models[i] = text;
                // Opened for the first time: ask which there are.
                load |= opened && chat().models.is_none() && chat_idle() && d.s.way().is_ok();
                load |= ui.button("Load models").on_hover_text("Ask the provider which models there are. This also shows whether the key works.").clicked();
                if load {
                    let mut c = chat();
                    let old = c.settings().clone();
                    c.settings = Some(d.s.clone());
                    c.ask_models();
                    c.settings = Some(old);
                }
            });
            ui.end_row();
            }
            if p.kind == Kind::Claude && !d.s.agent() {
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
                ui.colored_label(Color32::from_rgb(20, 130, 60), format!("The connection works: {} models that can build.", l.len()));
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
        let who = d.s.who();
        let mut mode = d.s.approval_of(&who);
        ui.horizontal(|ui| {
            ui.label("Permissions");
            ui.radio_value(&mut mode, super::ASK, "Ask").on_hover_text("Ask before every change to the model, and before files");
            ui.radio_value(&mut mode, super::EDITS, "Edits").on_hover_text("Changes to the model run (each message undoes as one step); saving, opening and exporting files ask");
            ui.radio_value(&mut mode, super::ALL, "All").on_hover_text("Everything runs without asking");
        });
        d.s.approvals.insert(who.clone(), mode);
        let mine: Vec<String> = d.s.always.iter().filter(|k| k.starts_with(&format!("{who}:"))).cloned().collect();
        if !mine.is_empty() {
            ui.horizontal(|ui| {
                let names: Vec<String> = mine.iter().map(|k| k[who.len() + 1..].replace('_', " ")).collect();
                ui.add(egui::Label::new(egui::RichText::new(format!("Always allowed: {}", names.join(", "))).weak()).truncate());
                if ui.small_button("Forget").clicked() {
                    d.s.always.retain(|k| !mine.contains(k));
                }
            });
        }
        if d.s.custom() {
            ui.checkbox(&mut d.s.pictures, "This model understands pictures");
        }
        if !d.error.is_empty() {
            ui.colored_label(Color32::from_rgb(190, 0, 0), &d.error);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ok = ui.add(egui::Button::new(if title.starts_with("Add") { "Add" } else { "OK" }).min_size(egui::vec2(76.0, 24.0))).clicked();
            cancel = ui.add(egui::Button::new("Cancel").min_size(egui::vec2(76.0, 24.0))).clicked();
        });
    });
    if d.s.provider != before.provider {
        let mut c = chat();
        c.models = None;
        c.asking_models = 0;
    }
    // Something else chosen: what was said of the last one no longer holds.
    if d.s.provider != before.provider || d.s.agent_id != before.agent_id {
        d.error.clear();
    }
    if ok {
        d.error = match if d.s.agent() { Ok(()) } else { d.s.way().and_then(|_| if d.s.ready() { Ok(()) } else { Err("Choose a model: press Load models, then the arrow.".into()) }) } {
            Ok(()) => String::new(),
            Err(e) => e,
        };
    }
    (ok && d.error.is_empty(), cancel || !open)
}
