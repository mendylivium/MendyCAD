//! Keyboard shortcuts: which keys do what, and Tools > Customize to change it.
//!
//! What the keys do is asked with `hit` (or `hit_ui`, from egui's side). Kept
//! are only the changes, in a file beside the preferences. Any button of the
//! toolbars can have keys as well, by its name in Search Commands. Esc,
//! Enter, Delete, Tab and the arrows are always what they are.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::input::ButtonInput;
use bevy::prelude::KeyCode;
use bevy_egui::egui::{self, Color32, Key, RichText, vec2};
use serde_json::{Value, json};

use crate::state::Cad;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    New,
    Open,
    Close,
    Save,
    SaveAs,
    Print,
    Undo,
    Redo,
    Copy,
    Paste,
    SelectAll,
    Rename,
    Rebuild,
    ForceRebuild,
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    Isometric,
    NormalTo,
    ZoomFit,
    ZoomOut,
    ZoomIn,
    Orientation,
    ViewSelector,
    SidePanel,
    ShortcutBar,
    Filter,
    FilterFaces,
    FilterEdges,
    FilterVertices,
    LineArc,
    NextDocument,
}

/// Category, name (also in the file) and the keys unless they are changed.
pub const ALL: [(Do, &str, &str, &str); 35] = [
    (Do::New, "File", "New", "Ctrl+N"),
    (Do::Open, "File", "Open", "Ctrl+O"),
    (Do::Close, "File", "Close", "Ctrl+W"),
    (Do::Save, "File", "Save", "Ctrl+S"),
    (Do::SaveAs, "File", "Save As", "Ctrl+Shift+S"),
    (Do::Print, "File", "Print", "Ctrl+P"),
    (Do::Undo, "Edit", "Undo", "Ctrl+Z"),
    (Do::Redo, "Edit", "Redo", "Ctrl+Y"),
    (Do::Copy, "Edit", "Copy", "Ctrl+C"),
    (Do::Paste, "Edit", "Paste", "Ctrl+V"),
    (Do::SelectAll, "Edit", "Select All", "Ctrl+A"),
    (Do::Rename, "Edit", "Rename", "F2"),
    (Do::Rebuild, "Edit", "Rebuild", "Ctrl+B"),
    (Do::ForceRebuild, "Edit", "Force Rebuild", "Ctrl+Q"),
    (Do::Front, "View", "Front", "Ctrl+1"),
    (Do::Back, "View", "Back", "Ctrl+2"),
    (Do::Left, "View", "Left", "Ctrl+3"),
    (Do::Right, "View", "Right", "Ctrl+4"),
    (Do::Top, "View", "Top", "Ctrl+5"),
    (Do::Bottom, "View", "Bottom", "Ctrl+6"),
    (Do::Isometric, "View", "Isometric", "Ctrl+7"),
    (Do::NormalTo, "View", "Normal To", "Ctrl+8"),
    (Do::ZoomFit, "View", "Zoom to Fit", "F"),
    (Do::ZoomOut, "View", "Zoom Out", "Z"),
    (Do::ZoomIn, "View", "Zoom In", "Shift+Z"),
    (Do::Orientation, "View", "View Orientation", "Space"),
    (Do::ViewSelector, "View", "View Selector", "Ctrl+Space"),
    (Do::SidePanel, "View", "Side Panel", "F9"),
    (Do::ShortcutBar, "Tools", "Shortcut bar", "S"),
    (Do::Filter, "Tools", "Selection Filter", "F5"),
    (Do::FilterFaces, "Tools", "Filter Faces", "X"),
    (Do::FilterEdges, "Tools", "Filter Edges", "E"),
    (Do::FilterVertices, "Tools", "Filter Vertices", "V"),
    (Do::LineArc, "Sketch", "Line or tangent arc", "A"),
    (Do::NextDocument, "Window", "Next Document", "Ctrl+Tab"),
];

/// Keys pressed together. (Keys are as they are printed on the keyboard for
/// letters, and by their place for the others: see `part_mode::keypad`.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Chord {
    pub fn text(&self) -> String {
        let on = |b: bool, t: &'static str| if b { t } else { "" };
        format!("{}{}{}{}", on(self.ctrl, "Ctrl+"), on(self.shift, "Shift+"), on(self.alt, "Alt+"), self.key.name())
    }

    pub fn read(t: &str) -> Option<Chord> {
        let mut c = Chord { ctrl: false, shift: false, alt: false, key: Key::A };
        let mut rest = t.trim();
        loop {
            if let Some(r) = rest.strip_prefix("Ctrl+") {
                (c.ctrl, rest) = (true, r);
            } else if let Some(r) = rest.strip_prefix("Shift+") {
                (c.shift, rest) = (true, r);
            } else if let Some(r) = rest.strip_prefix("Alt+") {
                (c.alt, rest) = (true, r);
            } else {
                break;
            }
        }
        c.key = Key::from_name(rest)?;
        c.problem().is_none().then_some(c)
    }

    /// Why it cannot be given to a command.
    pub fn problem(&self) -> Option<&'static str> {
        use Key as K;
        match self.key {
            K::Escape | K::Enter | K::Delete | K::Backspace => Some("Esc, Enter, Delete and Backspace always do the same."),
            K::ArrowUp | K::ArrowDown | K::ArrowLeft | K::ArrowRight => Some("The arrows turn the view."),
            K::Tab if !self.ctrl => Some("Tab goes to the next box."),
            K::F4 if self.alt => Some("Alt+F4 closes the window."),
            _ => None,
        }
    }

    fn of(e: &egui::Event) -> Option<Chord> {
        let egui::Event::Key { key, physical_key, pressed: true, repeat: false, modifiers: m } = e else { return None };
        // Shift+1 is still the key 1, whatever it types.
        let letter = key.name().len() == 1 && key.name().as_bytes()[0].is_ascii_alphabetic();
        Some(Chord { ctrl: m.ctrl || m.command, shift: m.shift, alt: m.alt, key: if letter { *key } else { physical_key.unwrap_or(*key) } })
    }
}

/// The changes: by name of the command. None: it has no keys any more.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys(BTreeMap<String, Option<Chord>>);

fn entry(d: Do) -> &'static (Do, &'static str, &'static str, &'static str) {
    &ALL[d as usize]
}

impl Keys {
    pub fn read(text: &str) -> Keys {
        let v: Value = serde_json::from_str(text).unwrap_or_default();
        let one = |(n, k): (&String, &Value)| {
            let t = k.as_str()?;
            Some((n.clone(), if t.is_empty() { None } else { Some(Chord::read(t)?) }))
        };
        Keys(v.as_object().into_iter().flatten().filter_map(one).collect())
    }

    pub fn text(&self) -> String {
        let all: serde_json::Map<String, Value> = self.0.iter().map(|(n, c)| (n.clone(), json!(c.map_or(String::new(), |c| c.text())))).collect();
        serde_json::to_string_pretty(&all).unwrap_or_default()
    }

    pub fn of(&self, name: &str) -> Option<Chord> {
        self.0.get(name).copied().unwrap_or_else(|| usual(name))
    }

    /// Which command has these keys.
    pub fn owner(&self, c: Chord) -> Option<String> {
        ALL.iter().map(|a| a.2).chain(self.0.keys().map(String::as_str)).find(|n| self.of(n) == Some(c)).map(str::to_string)
    }

    /// Give it to this command, and to no other.
    pub fn give(&mut self, name: &str, c: Option<Chord>) {
        if let Some(c) = c {
            while let Some(o) = self.owner(c) {
                self.put(&o, None);
            }
        }
        self.put(name, c);
    }

    fn put(&mut self, name: &str, c: Option<Chord>) {
        if usual(name) == c {
            self.0.remove(name);
        } else {
            self.0.insert(name.to_string(), c);
        }
    }

    fn tip(&self, text: &str) -> Option<String> {
        let (d, old) = ALL.iter().map(|a| (a, format!(" ({})", a.3))).find(|(_, t)| text.contains(t.as_str()))?;
        let new = self.of(d.2);
        (new != usual(d.2)).then(|| text.replace(&old, &new.map_or(String::new(), |c| format!(" ({})", c.text()))))
    }
}

fn usual(name: &str) -> Option<Chord> {
    ALL.iter().find(|a| a.2 == name).and_then(|a| Chord::read(a.3))
}

static NOW: Mutex<Option<Keys>> = Mutex::new(None);
/// Something was changed: tips are to be looked through.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// The window is open, and what is pressed is for it.
static OPEN: AtomicBool = AtomicBool::new(false);

fn path() -> Option<std::path::PathBuf> {
    Some(crate::recent::dir()?.join("shortcuts.json"))
}

fn with<R>(f: impl FnOnce(&Keys) -> R) -> R {
    let mut k = NOW.lock().unwrap_or_else(|e| e.into_inner());
    f(k.get_or_insert_with(|| {
        let k = Keys::read(&path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default());
        CHANGED.store(!k.0.is_empty(), Ordering::Relaxed);
        k
    }))
}

fn set(k: Keys) {
    CHANGED.store(!k.0.is_empty(), Ordering::Relaxed);
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(k);
    crate::lang::forget();
}

pub fn changed() -> bool {
    CHANGED.load(Ordering::Relaxed)
}

/// For the browser's storage.
pub fn text() -> String {
    with(Keys::text)
}

pub fn take_text(t: &str) {
    set(Keys::read(t));
}

/// A tip with the usual keys in it, "Save (Ctrl+S)", with those of now.
pub fn in_tip(text: &str) -> Option<String> {
    with(|k| k.tip(text))
}

/// The keys at the right of a menu's row, given the usual ones.
pub fn shown(usual: &str) -> String {
    match ALL.iter().find(|a| a.3 == usual) {
        Some(a) if changed() => with(|k| k.of(a.2)).map_or(String::new(), |c| c.text()),
        _ => usual.to_string(),
    }
}

/// Keys that no keyboard has, for the toolbar of the tablet: they stay
/// whatever is changed.
pub fn hidden(d: Do) -> KeyCode {
    match d {
        Do::Undo => KeyCode::F32,
        Do::Redo => KeyCode::F33,
        Do::ZoomFit => KeyCode::F34,
        _ => KeyCode::F35,
    }
}

/// Were the keys of this pressed just now?
pub fn hit(keys: &ButtonInput<KeyCode>, d: Do) -> bool {
    if OPEN.load(Ordering::Relaxed) {
        return false;
    }
    if matches!(d, Do::Undo | Do::Redo | Do::ZoomFit | Do::NormalTo) && keys.just_pressed(hidden(d)) {
        return true;
    }
    let Some(c) = with(|k| k.of(entry(d).2)) else { return false };
    let on = |a, b| keys.any_pressed([a, b]);
    // (The number pad types numbers, or moves; it is no shortcut.)
    let pad = |k: &KeyCode| format!("{k:?}").starts_with("Numpad");
    keys.get_just_pressed().any(|k| bevy_egui::helpers::bevy_to_egui_physical_key(k) == Some(c.key) && !pad(k))
        && on(KeyCode::ControlLeft, KeyCode::ControlRight) == c.ctrl
        && on(KeyCode::ShiftLeft, KeyCode::ShiftRight) == c.shift
        && on(KeyCode::AltLeft, KeyCode::AltRight) == c.alt
}

/// The same, where egui is asked.
pub fn hit_ui(ctx: &egui::Context, d: Do) -> bool {
    let c = with(|k| k.of(entry(d).2));
    c.is_some() && !OPEN.load(Ordering::Relaxed) && ctx.input(|i| i.events.iter().any(|e| Chord::of(e) == c))
}

/// Buttons of the toolbars that were given keys.
pub fn toolbar(ctx: &egui::Context) {
    if !changed() || OPEN.load(Ordering::Relaxed) || ctx.egui_wants_keyboard_input() {
        return;
    }
    let pressed: Vec<Chord> = ctx.input(|i| i.events.iter().filter_map(Chord::of).collect());
    for c in pressed {
        let name = with(|k| k.0.iter().find(|(n, x)| **x == Some(c) && usual(n).is_none() && !ALL.iter().any(|a| a.2 == n.as_str())).map(|x| x.0.clone()));
        if let Some(e) = name.and_then(|n| crate::search::named(&n)).filter(|e| e.enabled) {
            crate::search::choose(&e);
            ctx.request_repaint();
        }
    }
}

/// The window, while it is open.
#[derive(Clone, Debug, Default)]
pub struct Editor {
    keys: Keys,
    find: String,
    category: Option<&'static str>,
    with_keys: bool,
    chosen: Option<String>,
    /// Its next keys are taken.
    waiting: bool,
    /// Another has these keys: whose.
    clash: Option<(Chord, String)>,
    said: Option<&'static str>,
}

pub fn open(cad: &mut Cad) {
    cad.keys = Some(Editor { keys: with(Clone::clone), ..Default::default() });
}

/// Everything that can have keys: category, name, icon.
fn commands(k: &Keys) -> Vec<(&'static str, String, Option<crate::icons::Icon>)> {
    let mut all: Vec<_> = ALL.iter().map(|a| (a.1, a.2.to_string(), crate::icons::menu_icon(a.2))).collect();
    let more = crate::search::everything();
    for e in &more {
        if !all.iter().any(|a| a.1 == e.label) {
            let tab = e.tab.and_then(|t| crate::state::CmTab::ALL.into_iter().find(|c| *c as u8 == t));
            let place = match (e.mode, tab) {
                (1, Some(t)) => t.name(),
                (2, _) => "Assembly",
                (3, _) => "Drawing",
                _ => "Others",
            };
            all.push((place, e.label.clone(), e.icon));
        }
    }
    // Given keys before, but not drawn yet since the program started.
    for n in k.0.keys() {
        if !all.iter().any(|a| a.1 == *n) {
            all.push(("Others", n.clone(), None));
        }
    }
    all
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut e) = cad.keys.take() else {
        if !cfg!(test) {
            OPEN.store(false, Ordering::Relaxed);
        }
        return;
    };
    if !cfg!(test) {
        OPEN.store(true, Ordering::Relaxed);
    }
    let mut taken = false;
    if e.waiting && e.clash.is_none() {
        // (Ctrl+C and the like may come as Copy alone.)
        let key = |k| Chord { ctrl: true, shift: false, alt: false, key: k };
        let c = ctx.input(|i| {
            i.events.iter().find_map(|x| match x {
                egui::Event::Copy => Some(key(Key::C)),
                egui::Event::Cut => Some(key(Key::X)),
                egui::Event::Paste(_) => Some(key(Key::V)),
                x => Chord::of(x),
            })
        });
        if let Some(c) = c {
            taken = true;
            press(&mut e, c);
        }
    }
    let all = commands(&e.keys);
    let (mut shown, mut ok, mut cancel) = (true, false, false);
    egui::Window::new("Customize - Keyboard").id(egui::Id::new("customize_keys")).default_pos(egui::pos2(320.0, 206.0)).open(&mut shown).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.set_width(600.0);
        ui.allocate_ui_with_layout(vec2(600.0, 26.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
            ui.add_sized([62.0, 23.0], egui::Label::new("Category:"));
            let mut places: Vec<&'static str> = vec![];
            for a in &all {
                if !places.contains(&a.0) {
                    places.push(a.0);
                }
            }
            egui::ComboBox::from_id_salt("keys_category").width(150.0).selected_text(e.category.unwrap_or("All Commands")).show_ui(ui, |ui| {
                ui.selectable_value(&mut e.category, None, "All Commands");
                for p in places {
                    ui.selectable_value(&mut e.category, Some(p), p);
                }
            });
            ui.add_sized([44.0, 23.0], egui::Label::new("Show:"));
            egui::ComboBox::from_id_salt("keys_show").width(170.0).selected_text(if e.with_keys { "Commands with Shortcuts" } else { "All Commands" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut e.with_keys, false, "All Commands");
                ui.selectable_value(&mut e.with_keys, true, "Commands with Shortcuts");
            });
        });
        ui.allocate_ui_with_layout(vec2(600.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label("Search:");
            if ui.add(egui::TextEdit::singleline(&mut e.find).desired_width(300.0)).has_focus() {
                e.waiting = false;
            }
        });
        ui.separator();
        // As one reads it, in English or in the language shown.
        let l = crate::prefs::get().language;
        let find = e.find.trim().to_lowercase();
        let fits = |n: &str| find.is_empty() || n.to_lowercase().contains(&find) || crate::lang::translate(n, l).is_some_and(|t| t.to_lowercase().contains(&find));
        let rows: Vec<_> = all.iter().filter(|a| e.category.is_none_or(|c| c == a.0) && (!e.with_keys || e.keys.of(&a.1).is_some()) && fits(&a.1)).collect();
        let x = [0.0, 150.0, 430.0, 588.0];
        let cell = |ui: &egui::Ui, r: egui::Rect, i: usize, inset: f32, t: String, ink: Color32| {
            let r = egui::Rect::from_min_max(egui::pos2(r.left() + x[i] + 6.0 + inset, r.top()), egui::pos2(r.left() + x[i + 1], r.bottom()));
            ui.painter().with_clip_rect(r.intersect(ui.clip_rect())).text(r.left_center(), egui::Align2::LEFT_CENTER, t, egui::TextStyle::Button.resolve(ui.style()), ink);
        };
        let ink = ui.visuals().widgets.inactive.fg_stroke.color;
        let (head, _) = ui.allocate_exact_size(vec2(600.0, 22.0), egui::Sense::hover());
        ui.painter().rect_filled(head, 0.0, Color32::from_rgb(228, 231, 236));
        for (i, t) in ["Category", "Command", "Shortcut(s)"].into_iter().enumerate() {
            cell(ui, head, i, 0.0, t.into(), ink);
        }
        egui::ScrollArea::vertical().id_salt("keys_rows").max_height(300.0).min_scrolled_height(300.0).auto_shrink([false, false]).show_rows(ui, 22.0, rows.len(), |ui, range| {
            for (place, name, icon) in &rows[range] {
                let (r, resp) = ui.allocate_exact_size(vec2(588.0, 22.0), egui::Sense::click());
                let on = e.chosen.as_deref() == Some(name.as_str());
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 2.0, if on { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.hovered.weak_bg_fill });
                }
                cell(ui, r, 0, 0.0, place.to_string(), ui.visuals().weak_text_color());
                if let Some(i) = icon {
                    let at = egui::pos2(r.left() + x[1] + 14.0, r.center().y);
                    crate::icons::paint(ui.painter(), egui::Rect::from_center_size(at, vec2(16.0, 16.0)), *i, true);
                }
                cell(ui, r, 1, 20.0, name.clone(), ink);
                let keys = e.keys.of(name);
                if on && e.waiting {
                    cell(ui, r, 2, 0.0, "Press the keys...".into(), crate::ui::ACCENT);
                } else if let Some(c) = keys {
                    cell(ui, r, 2, 0.0, c.text(), if keys == usual(name) { ink } else { crate::ui::ACCENT });
                }
                if resp.clicked() {
                    (e.chosen, e.waiting, e.clash, e.said) = (Some(name.clone()), true, None, None);
                    ui.memory_mut(|m| m.stop_text_input());
                }
            }
        });
        ui.separator();
        // One row high whatever is said, so that nothing below moves.
        ui.allocate_ui(vec2(600.0, 28.0), |ui| {
            ui.set_min_height(28.0);
            ui.horizontal(|ui| {
                if let Some((c, whose)) = e.clash.clone() {
                    let whose = crate::lang::translate(&whose, l).unwrap_or(whose);
                    let used = "Already used by";
                    let used = crate::lang::translate(used, l).unwrap_or(used.into());
                    ui.label(RichText::new(format!("{} - {used}: {whose}", c.text())).color(Color32::from_rgb(190, 90, 0)).strong());
                    if ui.button("Reassign").clicked() {
                        if let Some(n) = &e.chosen {
                            e.keys.give(n, Some(c));
                        }
                        (e.clash, e.waiting) = (None, false);
                    }
                    if ui.button("Cancel").clicked() {
                        (e.clash, e.waiting) = (None, false);
                    }
                } else if let Some(s) = e.said {
                    ui.label(RichText::new(s).color(Color32::from_rgb(190, 60, 40)));
                } else {
                    ui.label(RichText::new("Click a command, then press the keys for it.").weak());
                }
            });
        });
        ui.horizontal(|ui| {
            let has = e.chosen.as_ref().is_some_and(|n| e.keys.of(n).is_some());
            if ui.add_enabled(has, egui::Button::new("Remove Shortcut")).clicked() {
                let n = e.chosen.clone().unwrap_or_default();
                e.keys.give(&n, None);
                (e.waiting, e.clash, e.said) = (false, None, None);
            }
            if ui.add_enabled(e.keys != Keys::default(), egui::Button::new("Reset to Defaults")).clicked() {
                e.keys = Keys::default();
                (e.waiting, e.clash, e.said) = (false, None, None);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(egui::Button::new("Cancel").min_size(vec2(80.0, 25.0))).clicked();
                ok = ui.add(egui::Button::new("OK").min_size(vec2(80.0, 25.0))).clicked();
            });
        });
    });
    cancel |= !taken && !e.waiting && ctx.input(|i| i.key_pressed(Key::Escape));
    if ok {
        let text = e.keys.text();
        set(e.keys);
        crate::lang::keep();
        if let Some(f) = path() {
            let done = f.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| crate::platform::write_atomic(&f, text));
            if let Err(x) = done {
                cad.set_status(format!("The shortcuts could not be saved: {x}"));
            }
        }
    } else if shown && !cancel {
        cad.keys = Some(e);
    }
}

/// Keys pressed for the command chosen.
fn press(e: &mut Editor, c: Chord) {
    let Some(name) = e.chosen.clone() else { return };
    (e.said, e.clash) = (None, None);
    match c.key {
        Key::Escape => e.waiting = false,
        Key::Delete | Key::Backspace => {
            e.keys.give(&name, None);
            e.waiting = false;
        }
        _ if c.problem().is_some() => e.said = c.problem(),
        _ => match e.keys.owner(c).filter(|o| *o != name) {
            Some(o) => e.clash = Some((c, o)),
            None => {
                e.keys.give(&name, Some(c));
                e.waiting = false;
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_keys() {
        for (i, a) in ALL.iter().enumerate() {
            assert_eq!(a.0 as usize, i, "{}", a.2);
            assert_eq!(Chord::read(a.3).map(|c| c.text()).as_deref(), Some(a.3));
            assert_eq!(Keys::default().owner(usual(a.2).unwrap()).as_deref(), Some(a.2), "two have {}", a.3);
        }
        assert!(["Enter", "Tab", "Ctrl+", "", "Alt+F4", "Left"].iter().all(|t| Chord::read(t).is_none()));
    }

    #[test]
    fn given_and_kept() {
        let mut k = Keys::default();
        let b = Chord::read("Ctrl+B").unwrap();
        // Taken from Rebuild, which then has none.
        k.give("Extruded Boss/Base", Some(b));
        assert_eq!((k.of("Rebuild"), k.of("Extruded Boss/Base"), k.owner(b).as_deref()), (None, Some(b), Some("Extruded Boss/Base")));
        k.give("Save", Chord::read("Alt+F6"));
        let back = Keys::read(&k.text());
        assert_eq!(back, k);
        assert_eq!(back.tip("Save (Ctrl+S)").as_deref(), Some("Save (Alt+F6)"));
        assert_eq!(back.tip("Rebuild (Ctrl+B)").as_deref(), Some("Rebuild"));
        assert_eq!(back.tip("Open (Ctrl+O)"), None);
        // Back as it was: nothing is kept of it.
        k.give("Extruded Boss/Base", None);
        k.give("Rebuild", Some(b));
        k.give("Save", Chord::read("Ctrl+S"));
        assert_eq!(k, Keys::default());
        // A file with something wrong in it does not spoil the rest.
        let odd = Keys::read(r#"{"Save": "Ctrl+Nonsense", "Open": "F7", "New": 5}"#);
        assert_eq!((odd.of("Save"), odd.of("Open"), odd.of("New")), (usual("Save"), Chord::read("F7"), usual("New")));
        assert_eq!(Keys::read("garbage"), Keys::default());
    }

    #[test]
    fn pressing_them() {
        let mut e = Editor { chosen: Some("Fillet".into()), waiting: true, ..Default::default() };
        press(&mut e, Chord::read("F5").unwrap());
        assert_eq!(e.clash.as_ref().map(|c| c.1.as_str()), Some("Selection Filter"));
        press(&mut e, Chord { ctrl: false, shift: false, alt: false, key: Key::Enter });
        assert!(e.said.is_some() && e.waiting);
        press(&mut e, Chord::read("Ctrl+Shift+F").unwrap());
        assert!(!e.waiting && e.keys.of("Fillet").unwrap().text() == "Ctrl+Shift+F");
        // By egui: a letter as it is printed, a number by its key.
        let ev = |key, physical, shift| egui::Event::Key { key, physical_key: Some(physical), pressed: true, repeat: false, modifiers: egui::Modifiers { shift, ..Default::default() } };
        assert_eq!(Chord::of(&ev(Key::Z, Key::Y, false)).unwrap().text(), "Z");
        assert_eq!(Chord::of(&ev(Key::Exclamationmark, Key::Num1, true)).unwrap().text(), "Shift+1");
    }
}
