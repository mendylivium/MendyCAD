//! Which AI, and the key to it.

use bevy_egui::egui::{self, Color32};
use serde_json::{Value, json};

use super::api::{Kind, Model, Way};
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
    /// Only the main tools, for free plans that count every token.
    pub light: bool,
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
            light: false,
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
        s.light = v["light"].as_bool().unwrap_or(false);
        s
    }

    pub(super) fn write(&self) -> Value {
        let map = |l: &[String]| -> Value { PROVIDERS.iter().zip(l).filter(|x| !x.1.is_empty()).map(|(p, t)| (p.id.to_string(), json!(t))).collect::<serde_json::Map<_, _>>().into() };
        json!({ "provider": PROVIDERS[self.provider].id, "keys": map(&self.keys), "models": map(&self.models), "url": self.url, "effort": self.effort, "ask_first": self.ask_first, "pictures": self.pictures, "light": self.light })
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
        Ok(Way { kind: p.kind, url, key, model: self.model().trim().into(), effort: self.effort.clone(), ask_first: self.ask_first, pictures: self.sees(), light: self.light })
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

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let id = egui::Id::new("ai_settings_draft");
    if !cad.ai_settings {
        return;
    }
    let mut d = ctx.data_mut(|m| m.get_temp::<Draft>(id)).unwrap_or_else(|| Draft { s: chat().settings().clone(), show: false, error: String::new(), pick: Pick::default() });
    let before = d.s.clone();
    let (mut open, mut ok, mut cancel, mut load) = (true, false, false, false);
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
        ui.checkbox(&mut d.s.ask_first, "Ask me before it saves, exports or opens files");
        ui.checkbox(&mut d.s.light, "Light mode: send only the main tools").on_hover_text("For free plans and small limits: each request is about a third smaller. The AI asks for the other tools when it needs them.");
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
