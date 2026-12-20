//! The chat, on the right side of the window.

use bevy_egui::egui::{self, Color32, CornerRadius, FontId, Margin, RichText, Stroke, pos2, text::LayoutJob, vec2};

use super::settings::PROVIDERS;
use super::{Item, chat};
use crate::state::Cad;

const INK: Color32 = Color32::from_rgb(30, 32, 36);
const WEAK: Color32 = Color32::from_rgb(110, 115, 125);
const ACCENT: Color32 = Color32::from_rgb(0, 102, 204);
const LINE: Color32 = Color32::from_rgb(205, 208, 214);
const VIOLET: Color32 = Color32::from_rgb(112, 72, 200);

/// Two sparkles.
fn sparkle(p: &egui::Painter, c: egui::Pos2, r: f32, color: Color32) {
    for (c, r) in [(c + vec2(-0.1 * r, 0.1 * r), r * 0.85), (c + vec2(0.75 * r, -0.7 * r), r * 0.35)] {
        let pts: Vec<egui::Pos2> = (0..8).map(|i| c + egui::Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4) * if i % 2 == 0 { r } else { r * 0.32 }).collect();
        // Not convex: each point of the star by itself.
        for i in [0, 2, 4, 6] {
            p.add(egui::Shape::convex_polygon(vec![c, pts[(i + 7) % 8], pts[i], pts[i + 1]], color, Stroke::NONE));
        }
    }
}

/// The button that shows and hides the chat.
pub fn toggle(ui: &mut egui::Ui, cad: &mut Cad) {
    let (r, resp) = ui.allocate_exact_size(vec2(46.0, 22.0), egui::Sense::click());
    if cad.ai_open || resp.hovered() {
        let (fill, line) = if cad.ai_open { (Color32::from_rgb(228, 220, 250), Color32::from_rgb(170, 145, 225)) } else { (Color32::from_rgb(238, 233, 250), Color32::from_rgb(200, 185, 235)) };
        ui.painter().rect(r, 4.0, fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    }
    sparkle(ui.painter(), pos2(r.left() + 14.0, r.center().y), 7.0, VIOLET);
    ui.painter().text(pos2(r.left() + 26.0, r.center().y), egui::Align2::LEFT_CENTER, "AI", FontId::proportional(12.5), VIOLET);
    if resp.on_hover_text("AI Assistant: say what it should build").clicked() {
        cad.ai_open = !cad.ai_open;
        cad.ai_focus = cad.ai_open;
    }
}

/// Simple Markdown as a text: bold, code, lists and headings.
pub(super) fn markdown(text: &str, size: f32, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let plain = |color| egui::TextFormat { font_id: FontId::proportional(size), color, line_height: Some(size * 1.4), ..Default::default() };
    let code_format = || egui::TextFormat { font_id: FontId::monospace(size - 1.0), color: INK, valign: egui::Align::Center, background: Color32::from_rgb(232, 234, 240), line_height: Some(size * 1.4), ..Default::default() };
    let mut fence = false;
    let mut first = true;
    for line in text.trim().lines() {
        if line.trim_start().starts_with("```") {
            fence = !fence;
            continue;
        }
        if !first {
            job.append("\n", 0.0, plain(INK));
        }
        first = false;
        if fence {
            job.append(line, 0.0, code_format());
            continue;
        }
        let t = line.trim_start();
        let (t, head) = match t.trim_start_matches('#') {
            h if h.len() < t.len() && h.starts_with(' ') => (h.trim_start(), true),
            _ => (t, false),
        };
        let t = match t.strip_prefix("- ").or(t.strip_prefix("* ")) {
            Some(rest) => {
                job.append("•  ", if line.starts_with("  ") { 20.0 } else { 6.0 }, plain(WEAK));
                rest
            }
            None => t,
        };
        // Bold has no font of its own: it is darker blue.
        let strong = Color32::from_rgb(0, 60, 140);
        for (i, part) in t.split("**").enumerate() {
            for (k, x) in part.split('`').enumerate() {
                if !x.is_empty() {
                    let f = if k % 2 == 1 { code_format() } else { plain(if i % 2 == 1 || head { strong } else { INK }) };
                    job.append(x, 0.0, f);
                }
            }
        }
    }
    job
}

pub fn panel(root: &mut egui::Ui, cad: &mut Cad) {
    super::set_mode(cad);
    super::follow(cad);
    if !cad.ai_open {
        return;
    }
    let mut focus = std::mem::take(&mut cad.ai_focus);
    egui::Panel::right("ai_panel").resizable(true).default_size(360.0).min_size(260.0).max_size(620.0).frame(egui::Frame::new().fill(Color32::from_rgb(250, 250, 252)).stroke(Stroke::new(1.0, LINE))).show(root, |ui| {
        // The head.
        egui::Frame::new().inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                sparkle(ui.painter(), r.center(), 8.0, VIOLET);
                ui.add(egui::Label::new(RichText::new("AI Assistant").size(14.0).strong()).truncate());
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("×").size(16.0)).frame(false)).on_hover_text("Close").clicked() {
                        cad.ai_open = false;
                    }
                    if ui.small_button("Settings").clicked() {
                        cad.ai_settings = true;
                    }
                    let some = !chat().items.is_empty();
                    if ui.add_enabled(some, egui::Button::new("New chat").small()).on_hover_text("Start a new conversation. This one is kept in History. The model stays as it is.").clicked() {
                        let mut c = chat();
                        c.save();
                        c.clear();
                        focus = true;
                    }
                    history(ui);
                });
            });
        });
        assistants(ui);
        let y = ui.cursor().top() - ui.spacing().item_spacing.y;
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, LINE));
        let (ready, busy, name, model, used) = {
            let mut c = chat();
            let s = c.settings();
            let (r, n, m) = (s.ready(), PROVIDERS[s.provider].name, s.model().to_string());
            let m = if s.agent() { c.agent_name().unwrap_or_default() } else { m };
            (r, c.busy(), n, m, c.used)
        };
        // The box to write in, at the bottom.
        egui::Panel::bottom("ai_input").show_separator_line(false).frame(egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 6, bottom: 8 })).show(ui, |ui| {
            if ready {
                // Each request carries the whole chat: a long one costs more each time.
                // Not for an agent: what it sends again comes from its cache.
                if used.2 > 40_000 && !busy && !chat().settings().agent() {
                    ui.label(RichText::new(format!("This chat is long: each request sends about {} tokens. New chat starts lighter.", count(used.2))).size(11.0).color(Color32::from_rgb(178, 92, 0)));
                }
                input(ui, cad, busy, focus);
                controls(ui);
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(if model.is_empty() { name } else { &model }).size(11.0).color(WEAK)).truncate());
                    if used.0 > 0 {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(format!("{} in, {} out", count(used.0), count(used.1))).size(11.0).color(WEAK)).on_hover_text(format!("Tokens of this chat; the last request sent {}. Parts that repeat cost less.", count(used.2)));
                        });
                    }
                });
            }
        });
        // In a place of its own, which what is in it cannot make wider: the
        // panel would grow with it, and the view of the model shrink.
        let place = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(place);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
        ui.shrink_clip_rect(place);
        egui::ScrollArea::vertical().id_salt("ai_chat").auto_shrink([false, false]).stick_to_bottom(true).show(&mut ui, |ui| {
            egui::Frame::new().inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !ready {
                    welcome(ui, cad);
                } else if chat().items.is_empty() {
                    ideas(ui, cad);
                }
                items(ui, busy);
            });
        });
    });
}

fn count(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.2}M", n as f64 / 1e6),
    }
}

fn welcome(ui: &mut egui::Ui, cad: &mut Cad) {
    ui.add_space(30.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), egui::Sense::hover());
        sparkle(ui.painter(), r.center(), 24.0, VIOLET);
        ui.add_space(6.0);
        ui.label(RichText::new("Tell the AI what to build").size(16.0).strong());
        ui.add_space(4.0);
        ui.label(RichText::new("It draws, extrudes and changes the model for you, right here. Use Claude Code with your own Claude subscription, or an API key from Claude, ChatGPT, Gemini or another provider.").color(WEAK));
        ui.add_space(12.0);
        if ui.add(egui::Button::new(RichText::new("Set up the AI...").color(Color32::WHITE)).fill(ACCENT).min_size(vec2(170.0, 30.0))).clicked() {
            cad.ai_settings = true;
        }
    });
}

fn ideas(ui: &mut egui::Ui, cad: &mut Cad) {
    ui.add_space(8.0);
    ui.label(RichText::new("What should we make?").size(15.0).strong());
    ui.label(RichText::new("Write in any language. What it does can be undone with Ctrl+Z. To point at something, right-click it in the model: Add Comment for AI.").color(WEAK));
    ui.add_space(8.0);
    for t in ["A plate of 80 × 50 × 6 mm with four 5 mm holes, 8 mm from the corners", "Round all outer edges by 2 mm", "Check this model: is anything wrong with it?", "Make a drawing of this with dimensions"] {
        let b = egui::Button::new(RichText::new(t).color(INK)).wrap().fill(Color32::WHITE).stroke(Stroke::new(1.0, LINE)).corner_radius(6.0).min_size(vec2(ui.available_width(), 30.0));
        if ui.add(b).clicked() {
            cad.ai_text = t.into();
            cad.ai_focus = true;
        }
    }
}

fn bubble<R>(ui: &mut egui::Ui, fill: Color32, line: Color32, left: i8, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, line))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(9, 6))
        .outer_margin(Margin { left, right: 0, top: 4, bottom: 4 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn items(ui: &mut egui::Ui, busy: bool) {
    let mut reply = None;
    let mut always = None;
    let mut c = chat();
    let last = c.items.len();
    for (n, item) in c.items.iter().enumerate() {
        match item {
            Item::User(t, with) => bubble(ui, Color32::from_rgb(222, 234, 250), Color32::from_rgb(190, 212, 240), 28, |ui| {
                for w in with {
                    ui.add(egui::Label::new(RichText::new(w).size(11.5).color(Color32::from_rgb(170, 40, 40))).truncate()).on_hover_text(w);
                }
                if t.is_empty() {
                    return;
                }
                ui.add(egui::Label::new(RichText::new(t).size(13.0).color(INK)).wrap());
            }),
            Item::Ai(t) if t.trim().is_empty() => {}
            Item::Ai(t) => {
                ui.add_space(3.0);
                let job = markdown(t, 13.0, ui.available_width());
                ui.add(egui::Label::new(job).wrap());
                ui.add_space(3.0);
            }
            Item::Thought(t) if t.trim().is_empty() => {}
            Item::Thought(t) => {
                // Its thinking: one dimmed line, all of it when opened.
                let id = egui::Id::new(("ai_thought", n));
                let open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
                let first = t.trim().lines().next().unwrap_or_default();
                let head = if open { "v  Thinking".to_string() } else { format!(">  Thinking: {first}") };
                if ui.add(egui::Label::new(RichText::new(head).size(11.5).italics().color(WEAK)).truncate().sense(egui::Sense::click())).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(id, !open));
                }
                if open {
                    ui.add(egui::Label::new(RichText::new(t.trim()).size(11.5).italics().color(WEAK)).wrap());
                }
            }
            Item::Plan(steps) => bubble(ui, Color32::WHITE, LINE, 0, |ui| {
                ui.label(RichText::new("Plan").size(12.0).strong().color(INK));
                for (step, status) in steps {
                    let (mark, color) = match status.as_str() {
                        "completed" => ("[x]", Color32::from_rgb(20, 140, 60)),
                        "in_progress" => ("[>]", VIOLET),
                        _ => ("[  ]", WEAK),
                    };
                    ui.add(egui::Label::new(RichText::new(format!("{mark} {step}")).size(12.0).color(color)).wrap());
                }
            }),
            Item::Tool { name, about, detail, done, .. } => {
                let id = egui::Id::new(("ai_tool", n));
                let open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
                let row = ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    let c = r.center();
                    let p = ui.painter();
                    match done {
                        None => {
                            p.circle_stroke(c, 5.0, Stroke::new(1.5, VIOLET));
                        }
                        Some(Ok(())) => {
                            let s = Stroke::new(1.8, Color32::from_rgb(20, 140, 60));
                            p.line_segment([c + vec2(-4.5, 0.0), c + vec2(-1.0, 3.5)], s);
                            p.line_segment([c + vec2(-1.0, 3.5), c + vec2(5.0, -4.0)], s);
                        }
                        Some(Err(_)) => {
                            let s = Stroke::new(1.6, Color32::from_rgb(200, 120, 0));
                            p.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], s);
                            p.line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], s);
                        }
                    }
                    let mut label = name.clone();
                    if let Some(f) = label.get_mut(0..1) {
                        f.make_ascii_uppercase();
                    }
                    let t = if about.is_empty() { label } else { format!("{label}: {about}") };
                    let arrow = if detail.is_empty() { "" } else if open { "v  " } else { ">  " };
                    let color = if matches!(done, Some(Err(_))) { Color32::from_rgb(170, 90, 0) } else { WEAK };
                    let r = ui.add(egui::Label::new(RichText::new(format!("{arrow}{t}")).size(12.0).color(color)).truncate().sense(egui::Sense::click()));
                    let r = if let Some(Err(e)) = done { r.on_hover_text(e) } else { r.on_hover_text("Click to see what went in and what came out") };
                    r.clicked()
                });
                // Click a row to see what it was given and what it answered.
                if row.inner && !detail.is_empty() {
                    ui.ctx().data_mut(|d| d.insert_temp(id, !open));
                }
                if open && !detail.is_empty() {
                    egui::Frame::new().fill(Color32::from_rgb(244, 245, 248)).stroke(Stroke::new(1.0, LINE)).corner_radius(4.0).inner_margin(Margin::same(6)).outer_margin(Margin { left: 20, right: 0, top: 0, bottom: 4 }).show(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt(("ai_tool_detail", n)).max_height(220.0).show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(detail.as_str()).monospace().size(11.0).color(INK)).wrap().selectable(true));
                        });
                    });
                }
            }
            Item::Ask { what, key, answer } => bubble(ui, Color32::from_rgb(255, 247, 224), Color32::from_rgb(230, 200, 120), 0, |ui| {
                ui.add(egui::Label::new(RichText::new(format!("{what}?")).size(13.0).color(INK)).wrap());
                match answer {
                    None => {
                        ui.horizontal(|ui| {
                            if ui.add(egui::Button::new("Allow").min_size(vec2(70.0, 24.0))).clicked() {
                                reply = Some(true);
                            }
                            if !key.is_empty() && ui.add(egui::Button::new("Always allow").min_size(vec2(84.0, 24.0))).on_hover_text("Allow this now, and from now on without asking").clicked() {
                                always = Some(key.clone());
                            }
                            if ui.add(egui::Button::new("Deny").min_size(vec2(60.0, 24.0))).clicked() {
                                reply = Some(false);
                            }
                        });
                    }
                    Some(yes) => {
                        ui.label(RichText::new(if *yes { "Allowed" } else { "Not allowed" }).size(11.5).color(WEAK));
                    }
                }
            }),
            Item::Note(t) => {
                ui.add(egui::Label::new(RichText::new(t).size(12.0).italics().color(WEAK)).wrap());
            }
            Item::Error(t) => bubble(ui, Color32::from_rgb(253, 236, 236), Color32::from_rgb(235, 180, 180), 0, |ui| {
                ui.add(egui::Label::new(RichText::new(t).size(12.5).color(Color32::from_rgb(160, 20, 20))).wrap());
            }),
        }
        let waits = matches!(item, Item::Ask { answer: None, .. });
        if n + 1 == last && busy && !waits {
            dots(ui);
        }
    }
    if let Some(yes) = reply {
        c.reply(yes);
    }
    if let Some(k) = always {
        c.reply_always(&k);
    }
}

/// It thinks.
fn dots(ui: &mut egui::Ui) {
    let t = ui.input(|i| i.time);
    let (r, _) = ui.allocate_exact_size(vec2(40.0, 18.0), egui::Sense::hover());
    for i in 0..3 {
        let k = ((t * 4.0 - i as f64 * 0.7).sin() * 0.5 + 0.5) as f32;
        ui.painter().circle_filled(pos2(r.left() + 6.0 + i as f32 * 10.0, r.center().y), 2.0 + k, VIOLET.gamma_multiply(0.35 + 0.65 * k));
    }
}

/// What will be sent along.
fn chips(ui: &mut egui::Ui) {
    let mut gone = None;
    let mut c = chat();
    for (i, a) in c.attached.iter().enumerate() {
        egui::Frame::new().fill(Color32::from_rgb(250, 238, 238)).stroke(Stroke::new(1.0, Color32::from_rgb(230, 190, 190))).corner_radius(5.0).inner_margin(Margin::symmetric(5, 2)).show(ui, |ui| {
            ui.horizontal(|ui| {
                if a.number > 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 9.0, Color32::from_rgb(214, 48, 49));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, a.number, FontId::proportional(11.0), Color32::WHITE);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("×").size(14.0)).frame(false)).on_hover_text("Remove").clicked() {
                        gone = Some(i);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&a.title).size(12.0).color(INK)).truncate()).on_hover_text(&a.title);
                    });
                });
            });
        });
    }
    if let Some(i) = gone {
        c.attached.remove(i);
    }
}

/// The saved chats, to open one again or forget it.
fn history(ui: &mut egui::Ui) {
    let busy = chat().busy();
    let r = ui.add_enabled(!busy, egui::Button::new("History").small());
    let id = egui::Id::new("ai_history");
    if r.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(id, !d.get_temp::<bool>(id).unwrap_or(false)));
    }
    if !ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        return;
    }
    let list = super::saved_chats();
    let mut close = false;
    let shown = egui::Area::new(id.with("list")).order(egui::Order::Foreground).fixed_pos(pos2(r.rect.right() - 330.0, r.rect.bottom() + 4.0)).show(ui.ctx(), |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_width(330.0);
            ui.label(RichText::new("Chats kept on this computer").size(11.5).color(WEAK));
            if list.is_empty() {
                ui.label(RichText::new("No chats kept yet.").color(WEAK));
            }
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for c in list.iter().take(200) {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").on_hover_text("Forget this chat").clicked() {
                            super::delete_saved(&c.file);
                        }
                        let days = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()).saturating_sub(c.time)) / 86400;
                        let when = match days {
                            0 => "today".to_string(),
                            1 => "yesterday".to_string(),
                            n => format!("{n} days ago"),
                        };
                        let title = if c.title.is_empty() { "Chat" } else { c.title.as_str() };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(when).size(11.0).color(WEAK));
                            let b = egui::Button::new(RichText::new(title).size(12.0).color(INK)).frame(false).truncate();
                            if ui.add_sized([ui.available_width(), 22.0], b).on_hover_text(title).clicked() {
                                let mut ch = chat();
                                ch.save();
                                ch.open_saved(&c.file);
                                close = true;
                            }
                        });
                    });
                }
            });
        });
    });
    // A click elsewhere closes it.
    let outside = ui.input(|i| i.pointer.any_pressed()) && ui.ctx().pointer_latest_pos().is_some_and(|p| !r.rect.contains(p) && !shown.response.rect.contains(p));
    close |= outside;
    if close || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.ctx().data_mut(|d| d.insert_temp(id, false));
    }
}

/// The assistants added in the settings: which one answers.
fn assistants(ui: &mut egui::Ui) {
    let s = chat().settings().clone();
    if s.profiles.is_empty() {
        return;
    }
    let shown = match s.active.filter(|a| s.profiles.get(*a) == Some(&s.current_profile())) {
        Some(a) => s.profile_name(a),
        None => "Other (as in Settings)".to_string(),
    };
    let mut pick = None;
    egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 0, bottom: 6 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Assistant").size(11.5).color(WEAK));
            egui::ComboBox::from_id_salt("ai_assistant").width(ui.available_width() - 8.0).selected_text(RichText::new(shown).size(12.0)).show_ui(ui, |ui| {
                for i in 0..s.profiles.len() {
                    if ui.selectable_label(s.active == Some(i), s.profile_name(i)).clicked() {
                        pick = Some(i);
                    }
                }
            });
        });
        if s.fallback && s.profiles.len() > 1 {
            ui.label(RichText::new("If it fails, the next one in Settings takes over.").size(10.5).color(WEAK));
        }
    });
    if let Some(i) = pick {
        let mut c = chat();
        let mut s = c.settings().clone();
        s.apply_profile(i);
        let _ = s.save();
        c.settings = Some(s);
    }
}

/// How freely it may act, and the agent's model: under the box to write in,
/// as in SolidCraft's composer.
fn controls(ui: &mut egui::Ui) {
    let (who, mode, agent) = {
        let mut c = chat();
        let s = c.settings();
        let who = s.who();
        (who.clone(), s.approval_of(&who), s.agent())
    };
    if agent {
        chat().warm_agent();
    }
    let (models, model) = chat().agent_models();
    let (efforts, effort) = chat().agent_efforts();
    ui.horizontal(|ui| {
        let names = ["Ask", "Edits", "All"];
        let mut m = mode;
        egui::ComboBox::from_id_salt("ai_mode").width(70.0).selected_text(RichText::new(names[m.min(2) as usize]).size(11.5)).show_ui(ui, |ui| {
            ui.selectable_value(&mut m, super::ASK, "Ask: before every change").on_hover_text("Ask before every change to the model, and before files");
            ui.selectable_value(&mut m, super::EDITS, "Edits: files ask").on_hover_text("Changes to the model run; saving, opening and exporting files ask");
            ui.selectable_value(&mut m, super::ALL, "All: never ask").on_hover_text("Everything runs without asking");
        });
        if m != mode {
            let mut c = chat();
            let mut s = c.settings().clone();
            s.approvals.insert(who, m);
            let _ = s.save();
            c.settings = Some(s);
        }
        if agent && !models.is_empty() {
            let shown = models.iter().find(|x| x.0 == model).map_or(model.clone(), |x| if x.1.is_empty() { x.0.clone() } else { x.1.clone() });
            let mut pick = None;
            egui::ComboBox::from_id_salt("ai_agent_model").width(150.0).selected_text(RichText::new(shown).size(11.5)).show_ui(ui, |ui| {
                for (v, n) in &models {
                    if ui.selectable_label(*v == model, if n.is_empty() { v } else { n }).clicked() {
                        pick = Some(v.clone());
                    }
                }
            });
            if let Some(v) = pick {
                chat().set_agent_model(&v);
            }
        }
        if agent && !efforts.is_empty() {
            let shown = efforts.iter().find(|x| x.0 == effort).map_or(effort.clone(), |x| if x.1.is_empty() { x.0.clone() } else { x.1.clone() });
            let mut pick = None;
            egui::ComboBox::from_id_salt("ai_agent_effort").width(76.0).selected_text(RichText::new(shown).size(11.5)).show_ui(ui, |ui| {
                for (v, n) in &efforts {
                    if ui.selectable_label(*v == effort, if n.is_empty() { v } else { n }).clicked() {
                        pick = Some(v.clone());
                    }
                }
            }).response.on_hover_text("Effort: how long it thinks before it answers (longer is slower, and uses more of your plan)");
            if let Some(v) = pick {
                chat().set_agent_effort(&v);
            }
        } else if agent && models.is_empty() && chat().agent_starting() {
            // Starting: its models come in a moment.
            ui.add(egui::Spinner::new().size(12.0));
            ui.label(RichText::new("Starting the agent...").size(11.0).color(WEAK));
        }
    });
}

fn input(ui: &mut egui::Ui, cad: &mut Cad, busy: bool, focus: bool) {
    let id = egui::Id::new("ai_text");
    let send_key = ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let mut send = send_key && !busy;
    egui::Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, Color32::from_rgb(170, 176, 190))).corner_radius(8.0).inner_margin(Margin::same(6)).show(ui, |ui| {
        chips(ui);
        egui::ScrollArea::vertical().id_salt("ai_text_scroll").max_height(140.0).show(ui, |ui| {
            let e = egui::TextEdit::multiline(&mut cad.ai_text).id(id).hint_text("Tell the AI what to build...").desired_rows(2).desired_width(f32::INFINITY).frame(egui::Frame::NONE).font(FontId::proportional(13.0));
            let r = ui.add(e);
            if focus {
                r.request_focus();
            }
        });
        ui.horizontal(|ui| {
            let tip = "Attach pictures or text files. To comment on a place of the model, right-click it.";
            let agent = chat().settings().agent();
            let tip = if agent { "Attach files: the agent gets their paths and reads them itself. To comment on a place of the model, right-click it." } else { tip };
            if ui.add(egui::Button::new("+ Attach").min_size(vec2(58.0, 24.0))).on_hover_text(tip).clicked() {
                if agent { super::attach::pick_by_path() } else { super::attach::pick_file() }
            }
            ui.label(RichText::new("Enter sends").size(10.5).color(WEAK)).on_hover_text("Shift+Enter: new line");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if busy {
                    if ui.add(egui::Button::new(RichText::new("Stop").color(Color32::WHITE)).fill(Color32::from_rgb(190, 60, 60)).min_size(vec2(58.0, 24.0))).clicked() {
                        chat().stop();
                    }
                } else {
                    let some = !cad.ai_text.trim().is_empty() || !chat().attached.is_empty();
                    send |= ui.add_enabled(some, egui::Button::new(RichText::new("Send").color(Color32::WHITE)).fill(ACCENT).min_size(vec2(58.0, 24.0))).clicked();
                }
            });
        });
    });
    if send && (!cad.ai_text.trim().is_empty() || !chat().attached.is_empty()) {
        let t = std::mem::take(&mut cad.ai_text);
        let mut c = chat();
        if !c.busy() {
            // What this message changes undoes as one step.
            c.turn_undo = Some(cad.undo.len());
            if c.seen.is_none() {
                c.seen = Some((cad.doc.clone(), cad.undo.len()));
            }
        }
        c.send(&t);
    }
}
