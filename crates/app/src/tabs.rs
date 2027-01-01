//! Several documents open at once, one in front: each kept whole (its
//! document, history, selection, assembly or drawing, and its kernel with
//! every feature built) while another is in front, so coming back to it
//! takes no rebuild.

use crate::commands::ViewRequest;
use crate::icons::Icon;
use crate::state::Cad;

/// What belongs to the program rather than to a document: it stays in
/// front when the documents change places.
fn carry(from: &mut Cad, to: &mut Cad) {
    to.home = false;
    to.reverse_wheel = from.reverse_wheel;
    to.ai_open = from.ai_open;
    to.ai_text = std::mem::take(&mut from.ai_text);
    to.options = from.options.take();
    to.notice = from.notice.take();
    to.answers = std::mem::take(&mut from.answers);
    to.pending = from.pending.take();
    to.quit = from.quit;
    to.side = from.side;
    to.out_version = to.out_version.max(from.out_version) + 1;
    let was = to.shape_version;
    to.shape_version = to.shape_version.max(from.shape_version) + 1;
    crate::sim::renumbered(to, was);
    crate::cam::renumbered(to, was);
    to.preview_version = to.preview_version.max(from.preview_version) + 1;
    to.tab_next = from.tab_next;
    // Copy in one document, paste in another (as SolidWorks does).
    to.clip_features = std::mem::take(&mut from.clip_features);
    to.clip_from = from.clip_from;
    to.clip_within = from.clip_within;
}

/// Can what is in front be kept aside for another document?
pub fn keepable(cad: &Cad) -> bool {
    !cad.home && !cad.lent && cad.loading.is_none() && (cad.sketch.is_none() || settles(cad)) && cad.pm.is_none() && cad.plugin_hold.is_none() && !cad.asm.as_ref().is_some_and(|a| a.busy())
}

/// Is there an open sketch that is simply left when another document comes?
/// (Not one that a command waits for.)
fn settles(cad: &Cad) -> bool {
    cad.asm.is_none() && cad.sketch.as_ref().is_some_and(|s| matches!(s.after, crate::state::AfterSketch::None))
}

/// The open sketch is left, with what was drawn.
fn settle(cad: &mut Cad) {
    if settles(cad) {
        crate::commands::exit_sketch(cad, true);
    }
}

/// A new document comes to the front; the one there is kept as a tab.
/// Returns false when it cannot be kept (then it is replaced, as before).
pub fn keep_front(cad: &mut Cad) -> bool {
    if !keepable(cad) {
        return false;
    }
    settle(cad);
    let mut tabs = std::mem::take(&mut cad.tabs);
    let at = cad.tab_at.min(tabs.len());
    let mut old = Box::new(std::mem::take(cad));
    carry(&mut old, cad);
    let kept = old.tab_id;
    tabs.insert(at, old);
    cad.tab_at = tabs.len();
    cad.tabs = tabs;
    cad.tab_next += 1;
    cad.tab_id = cad.tab_next;
    // Its kernel is kept with it; the new document starts its own.
    cad.park_kernel = Some(kept);
    cad.fresh_kernel = true;
    true
}

/// How many documents are open, the one in front too.
pub fn count(cad: &Cad) -> usize {
    cad.tabs.len() + usize::from(!cad.home)
}

/// Bring the document at place `j` (among all of them) to the front.
pub fn switch(cad: &mut Cad, j: usize) {
    if (j == cad.tab_at && !cad.home) || j >= cad.tabs.len() + usize::from(!cad.home) {
        return;
    }
    settle(cad);
    let mut all = std::mem::take(&mut cad.tabs);
    // On the start page there is no document in front to keep.
    let home = cad.home;
    let at = if home { all.len() } else { cad.tab_at.min(all.len()) };
    let mut front = Box::new(std::mem::take(cad));
    let kept = front.tab_id;
    let mut next = all.remove(if j < at { j } else { j - 1 });
    carry(&mut front, &mut next);
    if !home {
        all.insert(if j < at { at - 1 } else { at }, front);
    }
    *cad = *next;
    cad.tabs = all;
    cad.tab_at = j;
    cad.needs_rebuild = true;
    cad.fresh_kernel = true;
    cad.park_kernel = (!home).then_some(kept);
    cad.selection.clear();
    cad.view_requests.push(ViewRequest::Fit);
    catch_up(cad);
}

/// What was saved while it waited (in another tab, by its assembly, or by
/// another program) comes in, unless it was changed here.
fn catch_up(cad: &mut Cad) {
    if crate::platform::WEB || cad.home {
        return;
    }
    if cad.asm.is_some() {
        crate::assembly::reload_parts(cad);
        return;
    }
    if cad.dirty_file || cad.sketch.is_some() || cad.pm.is_some() {
        return;
    }
    let Some(p) = cad.path.clone().filter(|p| mendy_document::files::kind(p) == Some(mendy_document::files::Kind::Part)) else { return };
    let Some(mut doc) = std::fs::read_to_string(&p).ok().and_then(|t| mendy_document::Document::from_json(&t).ok()) else { return };
    crate::bodies::refresh(&mut doc, p.parent(), 0);
    doc.name = cad.doc.name.clone();
    // As saved: what is not kept in files (solver reports) does not count.
    if doc != cad.doc && doc.to_json() != cad.doc.to_json() {
        // Undo goes back to what it was.
        cad.undo.push_back(std::mem::replace(&mut cad.doc, doc));
        cad.redo.clear();
        cad.needs_rebuild = true;
        cad.set_status(format!("{} was saved elsewhere and is read again.", cad.doc.name));
    }
}

/// The files a document's window has open: the document in front, and the
/// assemblies or drawing waiting behind it.
fn files_of(c: &Cad) -> Vec<std::path::PathBuf> {
    let mut v: Vec<std::path::PathBuf> = vec![];
    // A drawing holds a copy of its part; the part opens a window of its own.
    if c.in_drawing {
        v.extend(c.drawing.as_ref().and_then(|d| d.path.clone()));
    } else {
        v.extend(c.path.clone());
    }
    if let Some(a) = &c.asm {
        v.extend(a.waiting_files().into_iter().map(|p| p.to_path_buf()));
    }
    v.iter().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone())).collect()
}

/// Is this the file of what is in front (Some(true)), or of a part or
/// assembly in front only together with others (Some(false))?
pub fn in_front(cad: &Cad, path: &std::path::Path) -> Option<bool> {
    if cad.home {
        return None;
    }
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let files = files_of(cad);
    // The assembly that all in front was opened from comes last.
    files.iter().position(|f| *f == path).map(|k| k + 1 == files.len())
}

/// A file that is open already comes to the front rather than being opened
/// twice (two copies would each be saved over the other). True when it was.
pub fn to_open_one(cad: &mut Cad, path: &std::path::Path) -> bool {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !cad.home && files_of(cad).contains(&path) {
        cad.set_status("It is open already.");
        return true;
    }
    let Some(k) = cad.tabs.iter().position(|t| files_of(t).contains(&path)) else { return false };
    if !keepable(cad) && !cad.home {
        cad.set_status("It is open in another tab: close what is open here to go to it.");
        return true;
    }
    let at = if cad.home { cad.tabs.len() } else { cad.tab_at.min(cad.tabs.len()) };
    switch(cad, if k < at { k } else { k + 1 });
    true
}

/// The document in front was closed: the next one comes forward. False when
/// there is none.
pub fn close_front(cad: &mut Cad) -> bool {
    if cad.tabs.is_empty() {
        return false;
    }
    let mut all = std::mem::take(&mut cad.tabs);
    let j = cad.tab_at.min(all.len() - 1);
    let mut next = all.remove(j);
    let mut front = std::mem::take(cad);
    carry(&mut front, &mut next);
    *cad = *next;
    cad.tabs = all;
    cad.tab_at = j;
    cad.needs_rebuild = true;
    cad.fresh_kernel = true;
    cad.view_requests.push(ViewRequest::Fit);
    catch_up(cad);
    true
}

/// Closes the first of the documents asked to be. One kept aside with
/// changes comes to the front first, where it is asked about; `Cancel`
/// leaves it and the rest open.
pub fn close_asked(cad: &mut Cad) {
    let Some(id) = cad.tab_close.first().copied() else { return };
    let rest = cad.tab_close.split_off(1);
    cad.tab_close.clear();
    if let Some(k) = cad.tabs.iter().position(|t| t.tab_id == id) {
        let at = cad.tab_at.min(cad.tabs.len());
        if !unsaved(&cad.tabs[k]) {
            cad.tabs.remove(k);
            cad.tab_at = if k < at { at - 1 } else { at };
        } else if cad.home || keepable(cad) {
            switch(cad, if k < at { k } else { k + 1 });
            crate::commands::close_doc(cad);
        } else {
            cad.set_status("Finish the current sketch or command first.");
            return;
        }
    } else if !cad.home && cad.tab_id == id {
        crate::commands::close_doc(cad);
    }
    // (One still there was not to be closed after all.)
    if !cad.tabs.iter().any(|t| t.tab_id == id) && (cad.home || cad.tab_id != id) {
        cad.tab_close = rest;
    }
}

/// Has it changes that are not saved?
pub fn unsaved(c: &Cad) -> bool {
    c.dirty_file || c.asm.as_ref().is_some_and(|a| a.unsaved()) || c.drawing.as_ref().is_some_and(|d| d.dirty)
}

/// Its name on the tab, and its icon.
pub fn title(c: &Cad) -> (String, Icon) {
    let star = if unsaved(c) { " *" } else { "" };
    if c.in_drawing {
        if let Some(d) = &c.drawing {
            return (format!("{} - Drawing{star}", d.d.name), Icon::Drawing);
        }
    }
    match &c.asm {
        Some(a) if c.in_assembly() => (format!("{}{star}", a.a.name), Icon::Assembly),
        _ => (format!("{}{star}", c.doc.name), Icon::Part),
    }
}

/// Before quitting: the next document kept aside with unsaved changes, not
/// asked about yet in this round (`seen`), comes to the front.
pub fn next_unsaved(cad: &mut Cad, seen: &mut Vec<u64>) -> bool {
    seen.push(cad.tab_id);
    let Some(k) = cad.tabs.iter().position(|t| unsaved(t) && !seen.contains(&t.tab_id)) else { return false };
    let at = cad.tab_at.min(cad.tabs.len());
    switch(cad, if k < at { k } else { k + 1 });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(cad: &mut Cad, n: &str) {
        cad.home = false;
        cad.doc.name = n.into();
    }

    #[test]
    fn kept_switched_and_closed() {
        let mut cad = Cad::default();
        named(&mut cad, "A");
        cad.dirty_file = true;
        assert!(keep_front(&mut cad));
        named(&mut cad, "B");
        assert!(keep_front(&mut cad));
        named(&mut cad, "C");
        assert_eq!(count(&cad), 3);
        assert_eq!(cad.tab_at, 2);
        let names = |c: &Cad| {
            let mut v: Vec<String> = c.tabs.iter().map(|t| t.doc.name.clone()).collect();
            v.insert(c.tab_at, format!("[{}]", c.doc.name));
            v.join(" ")
        };
        assert_eq!(names(&cad), "A B [C]");
        switch(&mut cad, 0);
        assert_eq!(names(&cad), "[A] B C");
        assert!(cad.dirty_file, "A keeps its changes");
        switch(&mut cad, 2);
        assert_eq!(names(&cad), "A B [C]");
        switch(&mut cad, 1);
        assert_eq!(names(&cad), "A [B] C");
        // What is kept for a crash is A too, not the saved one in front.
        assert_eq!(crate::platform::changed_doc(&cad).map(|c| c.doc.name.as_str()), Some("A"));
        // Quitting asks about A, the one with changes.
        let mut seen = vec![];
        assert!(next_unsaved(&mut cad, &mut seen));
        assert_eq!(cad.doc.name, "A");
        assert!(!next_unsaved(&mut cad, &mut seen));
        // Closed: the next one comes forward.
        assert!(close_front(&mut cad));
        assert_eq!(names(&cad), "[B] C");
        assert!(close_front(&mut cad));
        assert_eq!(names(&cad), "[C]");
        assert!(!close_front(&mut cad));
        assert!(crate::platform::changed_doc(&cad).is_none(), "all saved: nothing to offer back");
    }

    #[test]
    fn a_part_saved_elsewhere_is_read_again_and_not_opened_twice() {
        let dir = std::env::temp_dir().join(format!("mendy-tabs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Plate.mendy");
        let mut doc = mendy_document::Document::new("Plate");
        std::fs::write(&file, doc.to_json()).unwrap();
        let mut cad = Cad::default();
        named(&mut cad, "Plate");
        cad.path = Some(file.clone());
        cad.doc = doc.clone();
        assert!(keep_front(&mut cad));
        named(&mut cad, "Other");
        // The same file again: its tab comes forward.
        assert!(to_open_one(&mut cad, &file));
        assert_eq!(cad.doc.name, "Plate");
        assert!(!to_open_one(&mut cad, &dir.join("Else.mendy")));
        // Written while it waited (by an assembly that changed it).
        switch(&mut cad, 1);
        doc.next_id = 77;
        std::fs::write(&file, doc.to_json()).unwrap();
        switch(&mut cad, 0);
        assert_eq!((cad.doc.next_id, cad.undo.len()), (77, 1));
        // Nothing new: nothing read again.
        switch(&mut cad, 1);
        switch(&mut cad, 0);
        assert_eq!(cad.undo.len(), 1);
        // Changed here: kept.
        switch(&mut cad, 1);
        cad.tabs[0].dirty_file = true;
        doc.next_id = 99;
        std::fs::write(&file, doc.to_json()).unwrap();
        switch(&mut cad, 0);
        assert_eq!(cad.doc.next_id, 77);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn closed_from_their_tabs() {
        let mut cad = Cad::default();
        named(&mut cad, "A");
        for n in ["B", "C", "D"] {
            assert!(keep_front(&mut cad));
            named(&mut cad, n);
        }
        let id = |cad: &Cad, n: &str| if cad.doc.name == n { cad.tab_id } else { cad.tabs.iter().find(|t| t.doc.name == n).unwrap().tab_id };
        let names = |cad: &Cad| cad.tabs.iter().map(|t| t.doc.name.clone()).collect::<Vec<_>>();
        // One behind: the one in front stays there.
        cad.tab_close = vec![id(&cad, "B")];
        close_asked(&mut cad);
        assert_eq!((cad.doc.name.as_str(), names(&cad), cad.tab_at), ("D", vec!["A".to_string(), "C".into()], 2));
        // The one in front: the next comes.
        cad.tab_close = vec![id(&cad, "D")];
        close_asked(&mut cad);
        assert_eq!((cad.doc.name.as_str(), names(&cad)), ("C", vec!["A".to_string()]));
        // All of them: the start page.
        cad.tab_close = vec![id(&cad, "A"), id(&cad, "C")];
        close_asked(&mut cad);
        close_asked(&mut cad);
        assert!(cad.home && cad.tabs.is_empty() && cad.tab_close.is_empty());
    }
}
