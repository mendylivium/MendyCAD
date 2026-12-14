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
    to.out_version = to.out_version.max(from.out_version) + 1;
    to.shape_version = to.shape_version.max(from.shape_version) + 1;
    to.preview_version = to.preview_version.max(from.preview_version) + 1;
    to.tab_next = from.tab_next;
    // Copy in one document, paste in another (as SolidWorks does).
    to.clip_features = std::mem::take(&mut from.clip_features);
    to.clip_from = from.clip_from;
}

/// Can what is in front be kept aside for another document?
pub fn keepable(cad: &Cad) -> bool {
    !cad.home && !cad.lent && cad.loading.is_none() && cad.sketch.is_none() && cad.pm.is_none() && !cad.asm.as_ref().is_some_and(|a| a.busy())
}

/// A new document comes to the front; the one there is kept as a tab.
/// Returns false when it cannot be kept (then it is replaced, as before).
pub fn keep_front(cad: &mut Cad) -> bool {
    if !keepable(cad) {
        return false;
    }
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
    true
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
    }
}
