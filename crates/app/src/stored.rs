//! Files kept in the browser. A page has no folders to save in, so Save keeps
//! the document in the browser's own storage (IndexedDB, see `web/`), and Open
//! lists what is kept there. Download a Copy takes a file out.

use std::sync::Mutex;

use bevy_egui::egui::{self, Color32, FontId, RichText, Stroke, pos2, vec2};

use crate::icons::paint;
use crate::platform::{self, Opened, Pick};
use crate::recent::Kind;
use crate::state::Cad;

/// One kept file.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Stored {
    pub name: String,
    /// In characters.
    pub size: f64,
    /// Milliseconds since 1970.
    pub time: f64,
    /// The date and time, as the browser writes them.
    pub when: String,
}

enum Event {
    Listed(Vec<Stored>),
    Saved(String),
    Failed(String, String),
}

/// What is kept, newest first; None until the browser has said.
static LIST: Mutex<Option<Vec<Stored>>> = Mutex::new(None);
static EVENTS: Mutex<Vec<Event>> = Mutex::new(vec![]);
/// The Open window, and for what.
static WANT: Mutex<Option<Pick>> = Mutex::new(None);
/// A kept document to open, chosen from a list of recent ones.
static OPEN_NEXT: Mutex<Option<String>> = Mutex::new(None);

fn event(e: Event) {
    EVENTS.lock().unwrap_or_else(|e| e.into_inner()).push(e);
}

pub fn list() -> Vec<Stored> {
    LIST.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// Ask the browser again what it keeps.
pub fn refresh() {
    platform::with_host(|h| {
        (h.files_list)(Box::new(|json| {
            let mut l: Vec<Stored> = serde_json::from_str(&json).unwrap_or_default();
            l.sort_by(|a, b| b.time.total_cmp(&a.time));
            event(Event::Listed(l));
        }))
    });
}

/// Keep a file under this name, in place of one that had it, also with the
/// ending of an older version.
pub fn put(name: &str, text: &str) {
    let n = name.to_string();
    platform::with_host(|h| {
        (h.files_put)(name, text, Box::new(move |r| {
            event(match r {
                Ok(()) => {
                    if let Some(old) = mendy_document::files::twin(&n).filter(|o| list().iter().any(|f| &f.name == o)) {
                        remove(&old);
                    }
                    Event::Saved(n)
                }
                Err(e) => Event::Failed(n, e),
            });
            refresh();
        }))
    });
}

/// Open a kept file; it arrives like one picked from the computer.
pub fn open(name: &str, pick: Pick) {
    let n = name.to_string();
    platform::with_host(|h| {
        (h.files_get)(name, Box::new(move |r| {
            let text = r.map_err(|e| format!("{n} could not be read from the browser: {e}"));
            platform::deliver(Opened { pick, name: n, path: None, text, bytes: None });
        }))
    });
}

fn remove(name: &str) {
    platform::with_host(|h| (h.files_remove)(name, Box::new(refresh)));
}

/// Show the Open window for this kind of file.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // Only the browser opens this way.
pub fn ask_open(pick: Pick) {
    if LIST.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        refresh();
    }
    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = Some(pick);
}

/// What the browser said since the last frame.
pub fn receive(cad: &mut Cad) {
    if let Some(name) = OPEN_NEXT.lock().unwrap_or_else(|e| e.into_inner()).take() {
        open_doc(cad, name);
    }
    let events = std::mem::take(&mut *EVENTS.lock().unwrap_or_else(|e| e.into_inner()));
    for e in events {
        match e {
            Event::Listed(mut l) => {
                // Added fonts are kept here too, but are not documents.
                let fonts: Vec<String> = l.iter().filter(|f| f.name.starts_with(crate::font_pick::KEPT)).map(|f| f.name.clone()).collect();
                l.retain(|f| !f.name.starts_with(crate::font_pick::KEPT));
                crate::font_pick::load_from_browser(&fonts);
                *LIST.lock().unwrap_or_else(|e| e.into_inner()) = Some(l);
            }
            Event::Saved(name) => cad.set_status(format!("Saved {name} in this browser.")),
            Event::Failed(name, why) => {
                cad.set_status(format!("{name} was not saved: {why}. Use File > Download a Copy to keep it."));
                // It is not saved after all.
                match cad.drawing.as_mut() {
                    Some(d) => d.dirty = true,
                    None => cad.dirty_file = true,
                }
            }
        }
    }
}

/// The extensions a pick takes from the browser; None: only from the computer.
fn kinds(pick: Pick) -> Option<&'static [&'static str]> {
    match pick {
        Pick::Part => Some(mendy_document::files::ALL),
        Pick::Component => Some(mendy_document::files::COMPONENTS),
        Pick::Press | Pick::Compare | Pick::InsertPart => Some(mendy_document::files::PARTS),
        _ => None,
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] // Only the browser opens this way.
pub fn from_browser(pick: Pick) -> bool {
    kinds(pick).is_some()
}

fn size(chars: f64) -> String {
    if chars < 1e6 { format!("{:.0} KB", (chars / 1e3).max(1.0)) } else { format!("{:.1} MB", chars / 1e6) }
}

/// The Open window: the files kept in the browser, or one from the computer.
pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(pick) = *WANT.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let exts = kinds(pick).unwrap_or(&[]);
    let known = LIST.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    let files: Vec<Stored> = list().into_iter().filter(|f| exts.iter().any(|e| f.name.ends_with(&format!(".{e}")))).collect();
    let chosen_id = egui::Id::new("stored_chosen");
    let doomed_id = egui::Id::new("stored_doomed");
    let mut chosen = ctx.data(|d| d.get_temp::<String>(chosen_id));
    let mut doomed = ctx.data(|d| d.get_temp::<String>(doomed_id));
    let mut open_it: Option<String> = None;
    let (mut close, mut computer) = (false, false);
    let title = if pick == Pick::Part { "Open" } else { "Insert" };
    crate::prompt::modal(ctx, "stored_open", title, 520.0, |ui| {
        ui.label(RichText::new("In this browser").size(14.0).strong());
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if !known {
                ui.label(RichText::new("Looking…").weak());
            } else if files.is_empty() {
                ui.add_space(10.0);
                ui.label(RichText::new("Nothing is kept here yet. Save keeps a document in this browser.").weak());
                ui.add_space(10.0);
            }
            for f in &files {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), egui::Sense::click());
                let on = chosen.as_deref() == Some(&f.name);
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 3.0, if on { Color32::from_rgb(204, 224, 248) } else { Color32::from_rgb(228, 238, 250) });
                }
                if let Some(k) = Kind::of(&f.name) {
                    paint(ui.painter(), egui::Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(22.0, 22.0)), k.icon(), true);
                }
                let stem = f.name.rsplit_once('.').map_or(f.name.as_str(), |s| s.0);
                ui.painter().text(pos2(r.left() + 40.0, r.top() + 13.0), egui::Align2::LEFT_CENTER, stem, FontId::proportional(13.5), Color32::from_rgb(38, 42, 50));
                let kind = Kind::of(&f.name).map_or("", |k| k.label());
                ui.painter().text(pos2(r.left() + 40.0, r.top() + 29.0), egui::Align2::LEFT_CENTER, format!("{kind} · {} · {}", f.when, size(f.size)), FontId::proportional(11.5), Color32::from_rgb(120, 126, 137));
                // Delete, asked once more.
                let x = egui::Rect::from_center_size(pos2(r.right() - 40.0, r.center().y), vec2(64.0, 24.0));
                let sure = doomed.as_deref() == Some(&f.name);
                if resp.hovered() || sure {
                    let d = ui.interact(x, egui::Id::new(("stored_delete", &f.name)), egui::Sense::click());
                    let red = Color32::from_rgb(196, 52, 42);
                    ui.painter().rect(x, 3.0, if sure { red } else if d.hovered() { Color32::from_rgb(250, 226, 224) } else { Color32::WHITE }, Stroke::new(1.0, red), egui::StrokeKind::Inside);
                    ui.painter().text(x.center(), egui::Align2::CENTER_CENTER, if sure { "Sure?" } else { "Delete" }, FontId::proportional(12.0), if sure { Color32::WHITE } else { red });
                    if d.clicked() {
                        if sure {
                            remove(&f.name);
                            doomed = None;
                            if on {
                                chosen = None;
                            }
                        } else {
                            doomed = Some(f.name.clone());
                        }
                        continue;
                    }
                }
                if resp.double_clicked() {
                    open_it = Some(f.name.clone());
                } else if resp.clicked() {
                    chosen = Some(f.name.clone());
                    doomed = None;
                }
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new("Files stay in this browser on this computer, and are lost if its data is cleared. File > Download a Copy keeps one elsewhere.").size(11.5).weak());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if crate::prompt::button(ui, "From this computer…", false) {
                computer = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::prompt::button(ui, "Cancel", false) {
                    close = true;
                }
                let can = chosen.as_ref().is_some_and(|c| files.iter().any(|f| &f.name == c));
                if ui.add_enabled_ui(can, |ui| crate::prompt::button(ui, "Open", true)).inner {
                    open_it = chosen.clone();
                }
            });
        });
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && chosen.is_some() {
        open_it = chosen.clone();
    }
    if let Some(name) = open_it {
        open(&name, pick);
        cad.set_status(format!("Opening {name}…"));
        close = true;
    }
    if computer {
        platform::pick_from_computer(pick);
        close = true;
    }
    if close {
        *WANT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        chosen = None;
        doomed = None;
    }
    ctx.data_mut(|d| {
        match chosen {
            Some(c) => {
                d.insert_temp(chosen_id, c);
            }
            None => d.remove::<String>(chosen_id),
        }
        match doomed {
            Some(c) => {
                d.insert_temp(doomed_id, c);
            }
            None => d.remove::<String>(doomed_id),
        }
    });
}

/// Save As in the browser: the name to keep the document under.
static ASK_NAME: Mutex<Option<String>> = Mutex::new(None);
/// The old name stays selected until the user does something, so that typing replaces it.
static SELECT_ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Frames in which the keys and clicks are those that opened the window.
static OPENING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn ask_name(now: &str) {
    if LIST.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
        refresh();
    }
    *ASK_NAME.lock().unwrap_or_else(|e| e.into_inner()) = Some(now.to_string());
    SELECT_ALL.store(true, std::sync::atomic::Ordering::Relaxed);
    OPENING.store(2, std::sync::atomic::Ordering::Relaxed);
}

/// The name window; on OK, the document gets the name and is saved.
pub fn name_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut name) = ASK_NAME.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    let (ext, what) = match (&cad.drawing, &cad.asm) {
        (Some(_), _) => (mendy_document::drawing::EXT, "drawing"),
        (None, Some(_)) => (mendy_document::assembly::EXT, "assembly"),
        _ => (mendy_document::files::PART, "part"),
    };
    let (mut ok, mut cancel) = (false, false);
    crate::prompt::modal(ctx, "stored_name", "Save As", 400.0, |ui| {
        ui.label(format!("Keep this {what} in the browser as:"));
        ui.add_space(4.0);
        let opening = OPENING.load(std::sync::atomic::Ordering::Relaxed);
        if opening > 0 {
            OPENING.store(opening - 1, std::sync::atomic::Ordering::Relaxed);
        }
        // Typing over the old name replaces it, as in a selected field.
        if SELECT_ALL.load(std::sync::atomic::Ordering::Relaxed) && opening == 0 {
            let over = ui.input(|i| {
                i.events.iter().any(|e| match e {
                    egui::Event::Text(_) => true,
                    egui::Event::Key { key: egui::Key::Backspace | egui::Key::Delete, pressed: true, modifiers, .. } => !modifiers.command,
                    _ => false,
                })
            });
            if over {
                name.clear();
            }
        }
        let edit = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY));
        if !edit.has_focus() && ui.memory(|m| m.focused().is_none()) {
            edit.request_focus();
        }
        if SELECT_ALL.load(std::sync::atomic::Ordering::Relaxed) {
            let used = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::Text(_) | egui::Event::PointerButton { pressed: true, .. })));
            if used && edit.has_focus() && opening == 0 {
                SELECT_ALL.store(false, std::sync::atomic::Ordering::Relaxed);
            } else {
                let n = name.chars().count();
                let mut st = egui::TextEdit::load_state(ui.ctx(), edit.id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                egui::TextEdit::store_state(ui.ctx(), edit.id, st);
            }
        }
        let clean = clean(&name);
        let taken = list().iter().any(|f| f.name == format!("{clean}.{ext}"));
        ui.add_space(4.0);
        ui.label(RichText::new(if clean.is_empty() { "Give it a name." } else if taken { "A file of this name is kept already; it will be replaced." } else { " " }).size(11.5).color(if taken { Color32::from_rgb(178, 92, 0) } else { Color32::from_rgb(120, 126, 137) }));
        ui.add_space(10.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::prompt::button(ui, "Cancel", false) {
                cancel = true;
            }
            if ui.add_enabled_ui(!clean.is_empty(), |ui| crate::prompt::button(ui, "Save", true)).inner {
                ok = true;
            }
        });
        if opening == 0 && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !clean.is_empty() {
            ok = true;
        }
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cancel = true;
    }
    let mut slot = ASK_NAME.lock().unwrap_or_else(|e| e.into_inner());
    if cancel {
        *slot = None;
        return;
    }
    if !ok {
        *slot = Some(name);
        return;
    }
    *slot = None;
    drop(slot);
    let name = clean(&name);
    if let Some(d) = cad.drawing.as_mut() {
        d.d.name = name;
        crate::drawing::save(cad, false);
    } else if let Some(a) = cad.asm.as_mut() {
        a.a.name = name;
        crate::commands::save_doc(cad, false);
    } else {
        cad.doc.name = name;
        crate::commands::save_doc(cad, false);
    }
}

/// A name that can be a file name.
fn clean(name: &str) -> String {
    let n = name.trim();
    let n = mendy_document::files::stem(n);
    n.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect::<String>().trim().to_string()
}

/// Open a kept document in place of the one open, which may be saved first.
pub fn open_doc(cad: &mut Cad, name: String) {
    if crate::commands::confirm_discard(cad, crate::prompt::Next::OpenStored(name.clone())) {
        open(&name, Pick::Part);
    }
}

/// File > Open Recent in the browser: the documents kept there.
pub fn recent_menu(ui: &mut egui::Ui) {
    let files = list();
    if files.is_empty() {
        return;
    }
    crate::icons::submenu(ui, crate::icons::Icon::Open, "Open Recent", |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for f in files.iter().take(10) {
            let (r, resp) = ui.allocate_exact_size(vec2(270.0, 28.0), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, 2.0, Color32::from_rgb(214, 230, 248));
            }
            if let Some(k) = Kind::of(&f.name) {
                paint(ui.painter(), egui::Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), vec2(20.0, 20.0)), k.icon(), true);
            }
            let stem = f.name.rsplit_once('.').map_or(f.name.as_str(), |s| s.0);
            ui.painter().text(pos2(r.left() + 34.0, r.center().y), egui::Align2::LEFT_CENTER, stem, FontId::proportional(12.5), Color32::from_rgb(38, 42, 50));
            if resp.on_hover_text(format!("Kept in this browser, {}", f.when)).clicked() {
                *OPEN_NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(f.name.clone());
                ui.close();
            }
        }
    });
}

/// On the start page: the documents kept in the browser, newest first.
pub fn home_list(ui: &mut egui::Ui, files: &[Stored], left: f32, wide: f32) {
    const GAP: f32 = 12.0;
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), egui::Sense::hover());
    crate::ui::bold(ui.painter(), pos2(left, bar.top() + 18.0), "In this browser", 18.0, Color32::from_rgb(38, 42, 50));
    let columns = ((wide + GAP) / (300.0 + GAP)).floor().clamp(1.0, 3.0);
    let w = (wide + GAP) / columns - GAP;
    for row in files.chunks(columns as usize) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0 + GAP), egui::Sense::hover());
        for (i, f) in row.iter().enumerate() {
            let card = egui::Rect::from_min_size(pos2(left + i as f32 * (w + GAP), r.top()), vec2(w, 58.0));
            let resp = ui.interact(card, egui::Id::new(("stored_card", &f.name)), egui::Sense::click());
            let over = resp.hovered();
            let p = ui.painter();
            p.rect(card, 6.0, if over { Color32::from_rgb(240, 246, 254) } else { Color32::WHITE }, Stroke::new(1.0, if over { Color32::from_rgb(0, 102, 204) } else { Color32::from_rgb(214, 218, 226) }), egui::StrokeKind::Inside);
            let kind = Kind::of(&f.name);
            if let Some(k) = kind {
                p.rect_filled(egui::Rect::from_min_size(card.min, vec2(4.0, card.height())), egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, k.color());
                paint(p, egui::Rect::from_center_size(pos2(card.left() + 30.0, card.center().y), vec2(28.0, 28.0)), k.icon(), true);
            }
            let stem = f.name.rsplit_once('.').map_or(f.name.as_str(), |s| s.0);
            let mut job = egui::text::LayoutJob::simple_singleline(stem.to_string(), FontId::proportional(14.0), Color32::from_rgb(38, 42, 50));
            job.wrap = egui::text::TextWrapping::truncate_at_width(w - 64.0);
            let g = p.layout_job(job);
            p.galley(pos2(card.left() + 54.0, card.top() + 11.0), g, Color32::BLACK);
            p.text(pos2(card.left() + 54.0, card.top() + 41.0), egui::Align2::LEFT_CENTER, format!("{} · {}", kind.map_or("", |k| k.label()), f.when), FontId::proportional(11.5), Color32::from_rgb(120, 126, 137));
            if resp.on_hover_text(format!("{} · {}", f.name, size(f.size))).clicked() {
                *OPEN_NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(f.name.clone());
            }
        }
    }
}
