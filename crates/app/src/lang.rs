//! The language of the interface.
//!
//! The code says everything in English. Where text is laid out (`REWRITE` in
//! `vendor/epaint`), a text that is in `assets/lang/words.txt` is shown in the
//! language chosen; one that is not stays English. What one types is never
//! touched, and neither are drawing sheets, which must look as they print:
//! a drawing has a language of its own ([`crate::drawing::words`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use bevy_egui::egui::{self, FontData, FontDefinitions, FontFamily, text::LayoutJob};

/// Their own name, and the code; as the columns of the table.
pub const ALL: [(&str, &str); 10] = [
    ("English", "en-US"),
    ("Português (Brasil)", "pt-BR"),
    ("Español", "es-ES"),
    ("Deutsch", "de-DE"),
    ("Français", "fr-FR"),
    ("简体中文", "zh-CN"),
    ("日本語", "ja-JP"),
    ("Русский", "ru-RU"),
    ("Italiano", "it-IT"),
    ("한국어", "ko-KR"),
];
const ZH: u8 = 5;
const JA: u8 = 6;
const KO: u8 = 9;

const WORDS: &str = include_str!("../assets/lang/words.txt");

static NOW: AtomicU8 = AtomicU8::new(0);
/// What was looked up lately, in the language in use.
static SEEN: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

type Table = HashMap<String, [&'static str; 10]>;

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let rows = WORDS.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
        rows.filter_map(|l| {
            let c: Vec<&str> = l.split('|').collect();
            Some((ends(c[0]).0.to_lowercase(), <[&str; 10]>::try_from(c).ok()?.map(|w| ends(w).0)))
        })
        .collect()
    })
}

/// The place in [`ALL`] of a code like "fr-FR"; of "fr" too. An unknown one
/// or none is English.
pub fn by_code(code: &str) -> u8 {
    let two = |c: &str| c.get(..2).map(str::to_lowercase);
    ALL.iter().position(|a| a.1.eq_ignore_ascii_case(code)).or_else(|| ALL.iter().position(|a| two(a.1) == two(code))).unwrap_or(0) as u8
}

/// A text without the colon or dots at its end, and those.
fn ends(t: &str) -> (&str, &str) {
    let cut = t.trim_end_matches(['.', '…', ':', ' ']);
    // A sentence keeps its full stop.
    if t[cut.len()..].trim() == "." { (t, "") } else { t.split_at(cut.len()) }
}

/// A word or a name, as it is in the table.
fn word(t: &str, l: usize) -> Option<&'static str> {
    // The tab, not the part of a machine.
    if t == "CAM" {
        return None;
    }
    table().get(&t.to_lowercase()).map(|r| r[l]).filter(|w| !w.is_empty())
}

/// The text in the language, or None: it stays as it is.
pub fn translate(text: &str, l: u8) -> Option<String> {
    if l == 0 || !text.contains(|c: char| c.is_ascii_alphabetic()) || text.len() > 400 {
        return None;
    }
    let l = l as usize;
    let body = text.trim();
    let (before, after) = text.split_once(body).unwrap_or(("", ""));
    let done = whole(body, l).or_else(|| parts(body, l))?;
    Some(format!("{before}{done}{after}"))
}

fn whole(t: &str, l: usize) -> Option<String> {
    let (body, end) = ends(t);
    let broken = body.contains('\n');
    // "Extruded\nBoss/Base" on the ribbon.
    let flat = if broken { body.replace("\n/", "/").replace("/\n", "/").replace('\n', " ") } else { body.to_string() };
    let w = word(&flat, l)?;
    Some(if broken { format!("{}{end}", two_rows(w)) } else { format!("{w}{end}") })
}

/// Broken near the middle, for a button.
fn two_rows(w: &str) -> String {
    let n = w.chars().count();
    let width = |s: &str| s.chars().map(|c| if c as u32 > 0x2E80 { 2 } else { 1 }).sum::<usize>();
    if width(w) < 11 {
        return w.to_string();
    }
    // Japanese breaks before a word in katakana, Chinese anywhere, but
    // after a slash if there is one.
    let kana = |c: char| matches!(c, '\u{30A0}'..='\u{30FF}');
    let some = w.contains(kana);
    let wide = width(w) > n && !w.contains(' ');
    let at = w.char_indices().filter(|&(i, c)| i > 0 && (c == ' ' || w[..i].ends_with('/') || (wide && !w.contains('/') && (!some || (kana(c) && !w[..i].ends_with(kana))))));
    let best = at.min_by_key(|&(i, _)| width(&w[..i]).abs_diff(width(&w[i..])));
    best.map_or_else(|| w.to_string(), |(i, _)| format!("{}\n{}", w[..i].trim_end(), w[i..].trim_start()))
}

/// Texts of a known word and something more.
fn parts(t: &str, l: usize) -> Option<String> {
    // "New (Ctrl+N)"
    if let Some(i) = t.rfind(" (") && t.ends_with(')') && let Some(w) = whole(&t[..i], l) {
        return Some(format!("{w}{}", &t[i..]));
    }
    // "Solid Bodies(1)"
    if let Some(i) = t.rfind('(') && t.ends_with(')') && t[i + 1..t.len() - 1].bytes().all(|b| b.is_ascii_digit()) && let Some(w) = whole(&t[..i], l) {
        return Some(format!("{w}{}", &t[i..]));
    }
    // "Editing Part1", in the status bar.
    if let Some(name) = t.strip_prefix("Editing ") {
        return word("Editing", l).map(|w| format!("{w}: {name}"));
    }
    // "2:1   A3   Editing Sheet1", under a drawing.
    if let Some((a, _)) = t.split_once("   Editing ") {
        return parts(t[a.len()..].trim_start(), l).map(|w| format!("{a}   {w}"));
    }
    // "Follow Claude": the name stays. ("Follow Path" is a word of its own.)
    if let Some(name) = t.strip_prefix("Follow ").filter(|n| !n.contains(' ')) {
        return word("Follow", l).map(|w| format!("{w}: {name}"));
    }
    // "Part1  (editing)", in the tree.
    if let Some(name) = t.strip_suffix("(editing)") {
        return word("(editing)", l).map(|w| format!("{name}{w}"));
    }
    // "Material <not specified>"
    if let Some((a, b)) = t.strip_suffix('>').and_then(|x| x.split_once(" <")) {
        return whole(a, l).map(|w| format!("{w} <{}>", whole(b, l).as_deref().unwrap_or(b)));
    }
    // "*Front", in the View Palette.
    if let Some(name) = t.strip_prefix('*') {
        return whole(name, l).map(|w| format!("*{w}"));
    }
    // "Sheet1": names the program gives, that nothing refers to.
    for name in ["Sheet", "Drawing View", "Motion Study "] {
        if let Some(n) = t.strip_prefix(name).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            return word(name.trim(), l).map(|w| format!("{w}{}{n}", if w.is_ascii() || name.ends_with(' ') { " " } else { "" }).replace("  ", " "));
        }
    }
    // "Still working on it… 2 s", and a label above its text.
    for sep in ["… ", ":\n\n"] {
        if let Some((a, b)) = t.split_once(sep) {
            return whole(a, l).map(|w| format!("{w}{sep}{b}"));
        }
    }
    // "System Options - General", "Mass: 12 g"
    for sep in [" - ", ": "] {
        if let Some((a, b)) = t.split_once(sep) {
            let (x, y) = (whole(a, l), whole(b, l));
            // Two words, or a label and a value; not a sentence of the program.
            if x.is_some() && (y.is_some() || sep == ": ") {
                return Some(format!("{}{sep}{}", x.as_deref().unwrap_or(a), y.as_deref().unwrap_or(b)));
            }
        }
    }
    // "Hide Origin", "Show Floor Grid"
    let (verb, rest) = t.split_once(' ')?;
    if matches!(verb, "Show" | "Hide") && let (Some(v), Some(w)) = (word(verb, l), word(ends(rest).0, l)) {
        return Some(if [ZH, JA, KO].contains(&(l as u8)) && l as u8 != ZH { format!("{w} {v}") } else { format!("{v} {w}") });
    }
    None
}

/// Is 2.5 written 2,5 in the language chosen?
fn comma() -> bool {
    crate::drawing::words::comma(ALL[NOW.load(Ordering::Relaxed) as usize % ALL.len()].1)
}

/// A value and its unit: "12.5 mm", "Ø2.00", "R3.5"; not a version or a name.
fn value(t: &str) -> bool {
    const UNITS: [&str; 24] = ["mm", "cm", "m", "µm", "um", "nm", "in", "ft", "mil", "deg", "rad", "g", "kg", "lb", "N", "kN", "MPa", "s", "ms", "min", "R", "M", "x", "X"];
    let dots = |w: &str| w.matches('.').count() <= 1;
    t.contains('.')
        && t.len() < 60
        && t.split(|c: char| !(c.is_ascii_digit() || c == '.')).all(dots)
        && t.split(|c: char| !c.is_alphabetic() || c == 'Ø').all(|w| w.is_empty() || UNITS.contains(&w))
        && t.bytes().any(|b| b.is_ascii_digit())
}

/// What one types, with the decimal comma of the language chosen as a point:
/// "2,5 + 1". (Equations, which have commas of their own, are not read so.)
pub fn typed(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| c.get(i)).is_some_and(|c| c.is_ascii_digit());
    if !comma() {
        return t.to_string();
    }
    (0..c.len()).map(|i| if c[i] == ',' && digit(Some(i + 1)) && (i == 0 || digit(Some(i - 1)) || !c[i - 1].is_alphanumeric()) { '.' } else { c[i] }).collect()
}

/// `REWRITE`: what is shown instead of this text.
fn rewrite(job: &LayoutJob) -> Option<String> {
    let l = NOW.load(Ordering::Relaxed);
    let changed = crate::shortcuts::changed();
    // Text boxes keep the spaces at the end of their lines; nothing else does.
    if (l == 0 && !changed && !crate::mac::MAC) || job.keep_trailing_whitespace || job.sections.len() != 1 {
        return None;
    }
    if matches!(&job.sections[0].format.font_id.family, FontFamily::Name(n) if &**n == "sheet") {
        return None;
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_default();
    if let Some(t) = seen.get(&job.text) {
        return t.clone();
    }
    let keyed = changed.then(|| crate::shortcuts::in_tip(&job.text)).flatten();
    let done = translate(keyed.as_deref().unwrap_or(&job.text), l).or(keyed).or_else(|| (comma() && value(&job.text)).then(|| crate::drawing::words::number(ALL[l as usize % ALL.len()].1, &job.text)));
    let done = if crate::mac::MAC { crate::mac::keys_in(done.as_deref().unwrap_or(&job.text)).or(done) } else { done };
    if seen.len() > 4000 {
        seen.clear();
    }
    seen.insert(job.text.clone(), done.clone());
    done
}

/// Texts are looked up anew: a shortcut or the language changed.
pub fn forget() {
    *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// At the start of a frame: the language of the options. True if it changed.
pub fn follow() -> bool {
    let _ = egui::epaint::text::REWRITE.set(rewrite);
    let l = crate::prefs::get().language;
    if NOW.swap(l, Ordering::Relaxed) == l {
        return false;
    }
    forget();
    true
}

/// The Japanese, simplified Chinese and Korean characters of the tables.
pub const CJK: [&[u8]; 3] = [include_bytes!("../assets/lang/jp.ttf"), include_bytes!("../assets/lang/sc.ttf"), include_bytes!("../assets/lang/kr.ttf")];

/// The characters of the table's Chinese, Japanese and Korean, and with one
/// of those chosen the computer's own font for the others (names one types).
pub fn fonts(f: &mut FontDefinitions) {
    let l = crate::prefs::get().language;
    let mut order = vec![("jp", JA, CJK[0]), ("sc", ZH, CJK[1]), ("kr", KO, CJK[2])];
    // The same character is drawn differently in each: the chosen one's first.
    order.sort_by_key(|x| x.1 != l);
    let mut names: Vec<String> = vec![];
    for (n, _, data) in order {
        f.font_data.insert(n.into(), FontData::from_static(data).into());
        names.push(n.into());
    }
    if let Some((bytes, index)) = of_the_computer(l) {
        let mut d = FontData::from_owned(bytes);
        d.index = index;
        f.font_data.insert("cjk".into(), d.into());
        names.insert(1, "cjk".into());
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        f.families.entry(family).or_default().extend(names.iter().cloned());
    }
}

fn of_the_computer(l: u8) -> Option<(Vec<u8>, u32)> {
    let noto = ["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc"];
    // (In Noto's collection: Japanese, Korean, simplified Chinese.)
    let (windows, index) = match l {
        ZH => ("C:\\Windows\\Fonts\\msyh.ttc", 2),
        JA => ("C:\\Windows\\Fonts\\YuGothR.ttc", 0),
        KO => ("C:\\Windows\\Fonts\\malgun.ttf", 1),
        _ => return None,
    };
    std::fs::read(windows).ok().map(|b| (b, 0)).or_else(|| noto.iter().find_map(|p| std::fs::read(p).ok()).map(|b| (b, index)))
}

/// Tools > Language: each by its own name, for who cannot read the one shown.
pub fn menu(ui: &mut egui::Ui) {
    crate::icons::submenu(ui, crate::icons::Icon::Globe, "Language", |ui| {
        let mut p = crate::prefs::get();
        for (i, (name, _)) in ALL.iter().enumerate() {
            if crate::icons::menu_toggle(ui, p.language as usize == i, crate::icons::Icon::Globe, name).clicked() {
                p.language = i as u8;
                let _ = crate::prefs::set(p);
                keep();
                ui.close();
            }
        }
    });
}

/// The browser keeps no options, but the language and the keys, among its files.
pub const KEPT: &str = "settings:";

pub fn keep() {
    if crate::platform::WEB {
        let text = serde_json::json!({ "language": ALL[crate::prefs::get().language as usize].1, "keys": crate::shortcuts::text() }).to_string();
        crate::platform::with_host(|h| {
            (h.files_put)(KEPT, &text, Box::new(|r| {
                if let Err(e) = r {
                    bevy::log::warn!("the settings are not kept in the browser: {e}");
                }
            }))
        });
    }
}

pub fn load_from_browser() {
    crate::platform::with_host(|h| {
        (h.files_get)(KEPT, Box::new(|r| {
            let Some(v) = r.ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return };
            if let Some(i) = ALL.iter().position(|a| Some(a.1) == v["language"].as_str()) {
                let mut p = crate::prefs::get();
                p.language = i as u8;
                let _ = crate::prefs::set(p);
            }
            crate::shortcuts::take_text(v["keys"].as_str().unwrap_or_default());
            crate::platform::wake();
        }))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_whole() {
        let mut seen = std::collections::HashSet::new();
        for l in WORDS.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let c: Vec<&str> = l.split('|').collect();
            assert!(c.len() == 10 && c.iter().all(|w| !w.trim().is_empty() && w.trim() == *w), "{l}");
            assert!(seen.insert(ends(c[0]).0.to_lowercase()), "twice: {l}");
        }
        assert!(seen.len() > 600);
        // Each character can be drawn: the fonts have been made anew since.
        let mut f = FontDefinitions::default();
        fonts(&mut f);
        let ctx = egui::Context::default();
        ctx.set_fonts(f);
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let id = egui::FontId::proportional(12.0);
        for w in table().values().flatten().copied().chain(ALL.iter().map(|a| a.0)) {
            let bad: String = w.chars().filter(|c| !ctx.fonts_mut(|f| f.has_glyph(&id, *c))).collect();
            assert!(bad.is_empty(), "no glyph for {bad:?} in {w}");
        }
    }

    #[test]
    fn texts_are_found() {
        let de = |t: &str| translate(t, 3);
        assert_eq!(de("Save").as_deref(), Some("Speichern"));
        assert_eq!(de("SAVE").as_deref(), Some("Speichern"));
        assert_eq!(de("Save As...").as_deref(), Some("Speichern unter..."));
        assert_eq!(de("  System Options  ").as_deref(), Some("  Systemoptionen  "));
        assert_eq!(de("Save (Ctrl+S)").as_deref(), Some("Speichern (Ctrl+S)"));
        assert_eq!(de("System Options - General").as_deref(), Some("Systemoptionen - Allgemein"));
        assert_eq!(de("Solid Bodies(12)").as_deref(), Some("Volumenkörper(12)"));
        assert_eq!(de("Editing Block").as_deref(), Some("Bearbeitung: Block"));
        assert_eq!(de("CAM"), None);
        assert_eq!(de("Mass: 12 g").as_deref(), Some("Masse: 12 g"));
        assert_eq!(de("Extruded\nCut").as_deref(), Some("Linear ausgetragener\nSchnitt"));
        assert_eq!(translate("Extruded\nBoss/Base", 6).as_deref(), Some("押し出し\nボス/ベース"));
        assert_eq!(translate("Extruded\nBoss/Base", ZH).as_deref(), Some("拉伸凸台/\n基体"));
        assert_eq!(translate("Extruded\nCut", JA).as_deref(), Some("押し出し\nカット"));
        assert_eq!(translate("Show Origin", JA).as_deref(), Some("原点 表示"));
        // Names with numbers are what equations refer to; numbers stay.
        for t in ["Sketch1", "Boss-Extrude2", "12.5 mm", "", "Something nobody translated", "D1@Sketch1"] {
            assert_eq!(de(t), None, "{t}");
        }
        assert_eq!(translate("Save", 0), None);
        let fr = |t: &str| translate(t, 4);
        assert_eq!(fr("Material <not specified>").as_deref(), Some("Matériau <non spécifié>"));
        assert_eq!(fr("Plate  (editing)").as_deref(), Some("Plate  (en édition)"));
        assert_eq!(fr("*Front").as_deref(), fr("Front").map(|w| format!("*{w}")).as_deref());
        assert_eq!(fr("Still working on it… 2 s").as_deref(), Some("Toujours en cours… 2 s"));
        assert_eq!(fr("Jogged\nSection").map(|t| t.replace('\n', " ")).as_deref(), Some("Coupe brisée"));
        assert!(fr("Drawing View12").is_some_and(|t| t.ends_with(" 12")), "{:?}", fr("Drawing View12"));
        assert!(fr("Motion Study 1").is_some_and(|t| t.ends_with(" 1")));
        assert!(fr("2:1   A3   Editing Sheet1").is_some_and(|t| t.starts_with("2:1   A3   ") && t.ends_with(": Sheet1")));
        for t in ["12.5", "Ø12.5", "2.00mm", "2 x R3.5 mm", "-0.25 in", "45.5°"] {
            assert!(value(t), "{t}");
        }
        for t in ["0.23.3", "Plate 1.5", "12 mm", "bolt.mcpart", "D1.5@Sketch1", "."] {
            assert!(!value(t), "{t}");
        }
    }
}
