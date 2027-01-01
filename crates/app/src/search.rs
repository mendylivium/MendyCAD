//! Search Commands: every toolbar button notes itself here as it is drawn,
//! also those of the tabs that are not in front, which are drawn unseen. A
//! command that is chosen is "clicked" when its button is drawn next.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use bevy_egui::egui;

use crate::icons::Icon;

/// What is open: 0 nothing, 1 a part, 2 an assembly, 3 a drawing.
static MODE: AtomicU8 = AtomicU8::new(0);
/// The ribbon tab being drawn, for a command to bring it to the front.
static TAB: AtomicU8 = AtomicU8::new(u8::MAX);

#[derive(Clone, Debug)]
pub struct Entry {
    pub key: u64,
    pub label: String,
    pub tip: String,
    pub icon: Option<Icon>,
    pub enabled: bool,
    pub mode: u8,
    /// The ribbon tab it is on, if it is on one.
    pub tab: Option<u8>,
}

static FOUND: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static PENDING: Mutex<Option<(u64, u8)>> = Mutex::new(None);

/// Is the AI's pointer out, which has to know where the buttons are?
pub static WATCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Where buttons ("Extruded Cut"), tabs ("tab:Sketch") and rows of the tree
/// ("row:Sketch1") were drawn in this frame, and in the one before it.
static PLACES: Mutex<[Vec<(String, egui::Rect)>; 2]> = Mutex::new([Vec::new(), Vec::new()]);

/// Note where something is drawn, if it is seen.
pub fn seen(ui: &egui::Ui, kind: &str, label: &str, rect: egui::Rect) {
    if WATCHED.load(Ordering::Relaxed) && ui.is_visible() && ui.clip_rect().contains(rect.center()) {
        PLACES.lock().unwrap_or_else(|e| e.into_inner())[0].push((format!("{kind}{}", label.replace("\n/", "/").replace('\n', " ")), rect));
    }
}

static WANTED: Mutex<String> = Mutex::new(String::new());

/// The AI goes for this button: of those with a dropdown, the one that has
/// it shows it, as when it was chosen there.
pub fn want(label: &str) {
    *WANTED.lock().unwrap_or_else(|e| e.into_inner()) = label.to_string();
}

pub fn wanted(label: &str) -> bool {
    WATCHED.load(Ordering::Relaxed) && {
        let w = WANTED.lock().unwrap_or_else(|e| e.into_inner());
        !w.is_empty() && label.replace("\n/", "/").replace('\n', " ") == *w
    }
}

/// The same for what is painted rather than laid out.
pub fn painted(name: String, rect: egui::Rect) {
    PLACES.lock().unwrap_or_else(|e| e.into_inner())[0].push((name, rect));
}

/// Where that is now.
pub fn place(name: &str) -> Option<egui::Rect> {
    let p = PLACES.lock().unwrap_or_else(|e| e.into_inner());
    // (A body may have the name of its feature, which is further down.)
    p.iter().find_map(|l| l.iter().rfind(|x| x.0 == name)).map(|x| x.1)
}

/// Once a frame: a choice whose button is not drawn soon is dropped, so that
/// it cannot run later, when nobody expects it.
pub fn frame() {
    {
        let mut p = PLACES.lock().unwrap_or_else(|e| e.into_inner());
        p.swap(0, 1);
        p[0].clear();
    }
    let mut p = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, left)) = p.as_mut() {
        if *left == 0 {
            *p = None;
        } else {
            *left -= 1;
        }
    }
}

pub fn set_mode(m: u8) {
    MODE.store(m, Ordering::Relaxed);
}

/// The tab whose buttons are drawn now; None for the rest of the window.
pub fn set_tab(t: Option<u8>) {
    TAB.store(t.unwrap_or(u8::MAX), Ordering::Relaxed);
}

pub fn key(label: &str, tip: &str) -> u64 {
    // FNV-1a: the same each time.
    label.bytes().chain([0]).chain(tip.bytes()).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// A button was drawn: note it, and tell whether it was chosen in the search.
pub fn note(label: Option<&str>, tip: &str, icon: Option<Icon>, enabled: bool) -> bool {
    // A button with neither text nor tip cannot be found by its name.
    let shown = label.map(|l| l.replace("\n/", "/").replace('\n', " ")).filter(|l| !l.trim().is_empty()).unwrap_or_else(|| tip.split(" (").next().unwrap_or(tip).trim_end_matches('.').to_string());
    if shown.trim().is_empty() {
        return false;
    }
    let k = key(&shown, tip);
    let (mode, tab) = (MODE.load(Ordering::Relaxed), TAB.load(Ordering::Relaxed));
    let tab = (tab != u8::MAX).then_some(tab);
    {
        let mut f = FOUND.lock().unwrap_or_else(|e| e.into_inner());
        match f.iter_mut().find(|e| e.key == k && e.mode == mode) {
            Some(e) => {
                e.enabled = enabled;
                e.tab = tab.or(e.tab);
            }
            None => f.push(Entry { key: k, label: shown, tip: tip.to_string(), icon, enabled, mode, tab }),
        }
    }
    let mut p = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if p.is_some_and(|x| x.0 == k) && enabled {
        *p = None;
        return true;
    }
    false
}

/// Mark a response as clicked if its command was chosen.
pub fn click_if(resp: &mut egui::Response, chosen: bool) {
    if chosen {
        resp.flags.insert(egui::response::Flags::FAKE_PRIMARY_CLICKED);
    }
}

/// Commands of the open document that match the words typed, best first.
pub fn find(query: &str, most: usize) -> Vec<Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return vec![];
    }
    let mode = MODE.load(Ordering::Relaxed);
    let f = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    let mut hits: Vec<(u32, &Entry)> = f
        .iter()
        .filter(|e| e.mode == mode)
        .filter_map(|e| {
            let (l, t) = (e.label.to_lowercase(), e.tip.to_lowercase());
            let mut score = 0;
            for w in &words {
                score += if l.starts_with(w.as_str()) {
                    30
                } else if l.split_whitespace().any(|x| x.starts_with(w.as_str())) {
                    20
                } else if l.contains(w.as_str()) {
                    12
                } else if t.contains(w.as_str()) {
                    4
                } else {
                    return None;
                };
            }
            Some((score + u32::from(e.enabled) * 5, e))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.label.len().cmp(&b.1.label.len())));
    let mut seen = std::collections::HashSet::new();
    hits.into_iter().filter(|(_, e)| seen.insert(e.label.clone())).take(most).map(|(_, e)| e.clone()).collect()
}

/// The command of this name in the open document.
pub fn named(label: &str) -> Option<Entry> {
    let mode = MODE.load(Ordering::Relaxed);
    FOUND.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|e| e.mode == mode && e.label == label).max_by_key(|e| e.enabled).cloned()
}

/// The ribbon tabs with a command of this name.
#[cfg(not(target_arch = "wasm32"))]
pub fn tabs_of(label: &str) -> Vec<u8> {
    let mode = MODE.load(Ordering::Relaxed);
    FOUND.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|e| e.mode == mode && e.label == label).filter_map(|e| e.tab).collect()
}

/// Every button drawn so far, each name once.
pub fn everything() -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    let mut all: Vec<Entry> = FOUND.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|e| seen.insert(e.label.clone())).cloned().collect();
    all.sort_by_key(|e| (e.mode, e.tab.unwrap_or(u8::MAX)));
    all
}

/// Run it: its button is clicked when it is drawn next.
pub fn choose(e: &Entry) {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((e.key, 3));
}
