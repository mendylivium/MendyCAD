//! The words the program puts on a sheet, in the language of the drawing.
//!
//! They are in `assets/lang/sheet.txt` and are changed when the sheet is laid
//! out, so that a drawing can be given another language at any time. What
//! one types stays as it is.

use std::collections::HashMap;
use std::sync::OnceLock;

const WORDS: &str = include_str!("../../assets/lang/sheet.txt");

fn table() -> &'static HashMap<&'static str, [&'static str; 10]> {
    static T: OnceLock<HashMap<&'static str, [&'static str; 10]>> = OnceLock::new();
    T.get_or_init(|| {
        let rows = WORDS.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
        rows.filter_map(|l| <[&str; 10]>::try_from(l.split('|').collect::<Vec<_>>()).ok().map(|r| (r[0], r))).collect()
    })
}

/// A word of the program in the language of the drawing.
pub fn say(language: &str, word: &str) -> String {
    known(language, word).map_or(word, |w| w).to_string()
}

fn known(language: &str, word: &str) -> Option<&'static str> {
    let l = crate::lang::by_code(language) as usize;
    table().get(word).map(|r| r[l])
}

/// Is 440.8 written 440,8 there?
pub fn comma(language: &str) -> bool {
    matches!(crate::lang::ALL[crate::lang::by_code(language) as usize].1, "pt-BR" | "es-ES" | "de-DE" | "fr-FR" | "ru-RU" | "it-IT")
}

/// The numbers in a text of the program as the language writes them.
pub fn number(language: &str, text: &str) -> String {
    if !comma(language) || !text.contains('.') {
        return text.to_string();
    }
    let c: Vec<char> = text.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| c.get(i)).is_some_and(|c| c.is_ascii_digit());
    (0..c.len()).map(|i| if c[i] == '.' && digit(i.checked_sub(1)) && digit(Some(i + 1)) { ',' } else { c[i] }).collect()
}

/// The projection that is usual where the language is spoken: third angle?
pub fn third_angle(language: &str) -> bool {
    matches!(crate::lang::ALL[crate::lang::by_code(language) as usize].1, "en-US" | "ja-JP" | "ko-KR")
}

/// The headers of a table.
pub fn head(language: &str, mut rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    for t in rows.first_mut().into_iter().flatten() {
        *t = say(language, t);
    }
    rows
}

/// A text of the title block, before its properties are filled in:
/// "DRAWN", "SCALE $PRP:...", "SHEET $PRP:... OF $PRP:...".
pub fn label(language: &str, text: &str) -> String {
    if let Some(w) = known(language, text) {
        return w.to_string();
    }
    if let Some((a, b)) = text.strip_prefix("SHEET ").and_then(|t| t.split_once(" OF ")).filter(|(a, b)| a.starts_with("$PRP") && b.starts_with("$PRP")) {
        return say(language, "SHEET %1 OF %2").replace("%1", a).replace("%2", b);
    }
    match text.split_once(' ') {
        Some((w, rest)) if rest.starts_with("$PRP") => format!("{} {rest}", say(language, w)),
        _ => text.to_string(),
    }
}

/// The notes of the title block: the lines a new one has. `unit` is that of
/// the model, as "MILLIMETERS".
pub fn notes(language: &str, text: &str, unit: &str) -> String {
    let line = |l: &str| {
        if l == "DIMENSIONS ARE IN MILLIMETERS" {
            return say(language, "DIMENSIONS ARE IN %1").replace("%1", &say(language, unit));
        }
        for w in ["LINEAR", "ANGULAR"] {
            if let Some(rest) = l.strip_prefix(w).filter(|r| r.starts_with(':')) {
                return format!("{}{}", say(language, w), number(language, rest));
            }
        }
        if matches!(l, "UNLESS OTHERWISE SPECIFIED:" | "DO NOT SCALE DRAWING") { say(language, l) } else { l.to_string() }
    };
    text.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// The callout of a hole: "Ø6 THRU", "Ø6 DEPTH 12".
pub fn hole(language: &str, text: &str) -> String {
    if crate::lang::by_code(language) == 0 {
        return text.to_string();
    }
    text.split('\n').map(|l| l.split(' ').map(|w| if matches!(w, "THRU" | "DEPTH") { say(language, w) } else { w.to_string() }).collect::<Vec<_>>().join(" ")).map(|l| number(language, &l)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_sheets() {
        let rows: Vec<Vec<&str>> = WORDS.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|l| l.split('|').collect()).collect();
        assert!(rows.iter().all(|r| r.len() == 10 && r.iter().all(|w| !w.trim().is_empty())));
        assert_eq!(rows.len(), table().len(), "a word is there twice");
        // Each letter is in some font, so that it prints.
        for w in rows.iter().flatten() {
            let bad: String = w.chars().filter(|c| ![mendy_document::text::DEFAULT_DATA].into_iter().chain(crate::lang::CJK).any(|f| mendy_document::text::has_letter(f, *c))).collect();
            assert!(bad.is_empty(), "no letter for {bad:?} in {w}");
        }
        assert_eq!(say("fr-FR", "ITEM NO."), "REPÈRE");
        assert_eq!(say("", "ITEM NO."), "ITEM NO.");
        assert_eq!(say("en-US", "QTY."), "QTY.");
        assert_eq!(label("pt-BR", "SHEET $PRP:\"SW-Current Sheet\" OF $PRP:\"SW-Total Sheets\""), "FOLHA $PRP:\"SW-Current Sheet\" DE $PRP:\"SW-Total Sheets\"");
        assert_eq!(label("fr-FR", "SCALE $PRP:\"SW-Sheet Scale\""), "ÉCHELLE $PRP:\"SW-Sheet Scale\"");
        assert_eq!(label("fr-FR", "My own words"), "My own words");
        assert_eq!(notes("fr", "DIMENSIONS ARE IN MILLIMETERS\nLINEAR: ±0.1\nPaint it", "INCHES"), "COTES EN POUCES\nLINÉAIRE: ±0,1\nPaint it");
        assert_eq!(notes("", "DIMENSIONS ARE IN MILLIMETERS", "INCHES"), "DIMENSIONS ARE IN INCHES");
        assert_eq!(hole("fr-FR", "4X Ø6.5 THRU\nM6 DEPTH 12"), "4X Ø6,5 DÉBOUCHANT\nM6 PROF. 12");
        assert_eq!(number("pt-BR", "Tubo d63 x 4.7 L440.8."), "Tubo d63 x 4,7 L440,8.");
        assert_eq!(number("ja-JP", "440.8"), "440.8");
        assert!(third_angle("") && third_angle("ja-JP") && !third_angle("fr-FR"));
    }
}
