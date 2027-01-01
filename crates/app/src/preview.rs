//! The small picture a saved file carries, for file managers: a PNG as
//! base64 under the key "preview", always the first one, on a line of its
//! own. A thumbnailer needs only that line (see packaging/linux/install.sh),
//! not the model; programs from before it skip the key.

use std::path::{Path, PathBuf};

use crate::state::Cad;

const SIZE: usize = 256;
const HEAD: &str = "  \"preview\": \"";

/// What goes into the file being saved.
pub enum Shot {
    /// The model as it is now; None when there is nothing to see.
    Now(Option<String>),
    /// The model is being rebuilt: the picture the file has stays until then.
    Later,
}

/// A saved file that gets its picture once the model is up to date: where it
/// is, and what was written there.
pub struct Waiting {
    path: PathBuf,
    sum: u64,
}

#[cfg(not(target_arch = "wasm32"))]
fn png(rgb: &[u8]) -> String {
    use crate::mcp::png;
    png::base64(&png::encode(SIZE, SIZE, rgb))
}

/// The browser's files have none: there is no file manager to show it.
#[cfg(target_arch = "wasm32")]
fn png(_: &[u8]) -> String {
    String::new()
}

fn sum(text: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

pub fn up_to_date(cad: &Cad) -> bool {
    !cad.needs_rebuild && !cad.lent && cad.loading.is_none()
}

/// The part or assembly in front.
pub fn model(cad: &mut Cad) -> Shot {
    if !up_to_date(cad) {
        return Shot::Later;
    }
    // (Painted since the last frame, or there is no window: the appearances
    // of its faces are still to be found.)
    crate::looks::resolve(cad);
    let seen = !cad.out.mesh.indices.is_empty();
    Shot::Now(seen.then(|| png(&crate::recent::model(cad, crate::camera::StdView::Trimetric.rotation(), SIZE, SIZE))))
}

/// A sheet of a drawing.
pub fn sheet(page: &mendy_document::plot::Page) -> Shot {
    Shot::Now(Some(png(&crate::recent::sheet(page, SIZE, SIZE))))
}

/// The picture in the text of a file, as base64.
fn of(text: &str) -> Option<&str> {
    text.strip_prefix("{\n")?.strip_prefix(HEAD)?.split_once('"').map(|(p, _)| p).filter(|p| !p.is_empty())
}

/// The text of a file with this picture in it, instead of any it had.
fn put(text: &str, picture: Option<&str>) -> String {
    let Some(mut rest) = text.strip_prefix("{\n") else { return text.to_string() };
    if rest.starts_with(HEAD) {
        rest = rest.split_once('\n').map_or(rest, |(_, r)| r);
    }
    match picture {
        Some(p) => format!("{{\n{HEAD}{p}\",\n{rest}"),
        None => format!("{{\n{rest}"),
    }
}

/// The text to save at `path`.
pub fn with(text: &str, shot: &Shot, path: &Path) -> String {
    match shot {
        Shot::Now(p) => put(text, p.as_deref()),
        Shot::Later => keep(text, path),
    }
}

/// The same, with the picture the file there has now, if any.
pub fn keep(text: &str, path: &Path) -> String {
    let old = std::fs::read_to_string(path).unwrap_or_default();
    put(text, of(&old))
}

/// After `text` was saved at `path`: when its picture is still to come, it
/// is put in by [`finish`].
pub fn saved(cad: &mut Cad, shot: &Shot, path: &Path, text: &str) {
    // As recent::update names it.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if matches!(shot, Shot::Later) {
        cad.preview_waits = Some(Waiting { path, sum: sum(text.as_bytes()) });
    } else if cad.preview_waits.as_ref().is_some_and(|w| w.is_for(&path)) {
        cad.preview_waits = None;
    }
}

/// The model is up to date: the picture for the file saved before that. Only
/// into what was saved then; a file changed since by another program is left
/// as it is.
pub fn finish(waits: Waiting, shot: &Shot) {
    let Shot::Now(Some(p)) = shot else { return };
    let Ok(text) = std::fs::read_to_string(&waits.path) else { return };
    if sum(text.as_bytes()) == waits.sum {
        // Only a picture: the save itself went well and was reported.
        let _ = crate::platform::write_atomic(&waits.path, put(&text, Some(p)));
    }
}

/// Has the file there no picture yet: one saved by a program from before
/// there were any, or in the browser?
pub fn missing(path: &Path) -> bool {
    use std::io::Read;
    let mut start = vec![];
    let read = std::fs::File::open(path).and_then(|f| f.take(2 + HEAD.len() as u64).read_to_end(&mut start));
    read.is_ok() && start.starts_with(b"{\n") && &start[2..] != HEAD.as_bytes()
}

/// Its picture put into a file that has none. The file is as old as it was:
/// nothing of the model changed.
pub fn add(path: &Path, shot: &Shot) -> bool {
    let Shot::Now(Some(p)) = shot else { return false };
    if p.is_empty() || !missing(path) {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(path) else { return false };
    let time = std::fs::metadata(path).and_then(|m| m.modified());
    if crate::platform::write_atomic(path, put(&text, Some(p))).is_err() {
        return false;
    }
    if let (Ok(t), Ok(f)) = (time, std::fs::File::options().write(true).open(path)) {
        let _ = f.set_modified(t);
    }
    true
}

/// `mendy-cad --pictures <files or folders>`: pictures for all of the files
/// there that have none, without a window.
#[cfg(not(target_arch = "wasm32"))]
pub fn add_from_command_line(places: Vec<PathBuf>) {
    let mut files = vec![];
    let mut open = places;
    while let Some(p) = open.pop() {
        if p.is_dir() {
            // (A link may lead back to where it is.)
            let inner = std::fs::read_dir(&p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()));
            open.extend(inner.map(|e| e.path()));
        } else if mendy_document::files::kind(&p).is_some() && missing(&p) {
            files.push(p);
        }
    }
    files.sort();
    let (n, mut done) = (files.len(), 0);
    let mut kernel = mendy_kernel::Kernel::new();
    for (i, p) in files.into_iter().enumerate() {
        let ok = picture_of(&p, &mut kernel).is_some_and(|s| add(&p, &s));
        done += ok as usize;
        println!("{} of {n}: {}{}", i + 1, p.display(), if ok { "" } else { " (no picture could be made)" });
    }
    println!("{done} of {n} files have their picture now.");
}

/// The picture of a file as base64, for a program that shows it: one that
/// has none of its own.
#[cfg(not(target_arch = "wasm32"))]
pub fn of_file(path: &Path) -> Option<String> {
    match picture_of(path, &mut mendy_kernel::Kernel::new())? {
        Shot::Now(p) => p,
        Shot::Later => None,
    }
}

/// The picture of a file, opened for that alone.
#[cfg(not(target_arch = "wasm32"))]
fn picture_of(path: &Path, kernel: &mut mendy_kernel::Kernel) -> Option<Shot> {
    let mut cad = Cad::default();
    crate::bodies::open_source(&mut cad, path.to_path_buf());
    // (An assembly may need more than one: its parts, then itself.)
    for _ in 0..8 {
        if up_to_date(&cad) {
            break;
        }
        crate::commands::rebuild(&mut cad, kernel);
    }
    if !up_to_date(&cad) {
        return None;
    }
    if cad.in_drawing { crate::drawing::front_page(&mut cad, kernel).map(|p| sheet(&p)) } else { Some(model(&mut cad)) }
}

impl Waiting {
    pub fn is_for(&self, path: &Path) -> bool {
        self.path == path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::{Document, assembly::Assembly, drawing::Drawing};

    /// Old and new programs read a file with a picture in it.
    #[test]
    fn a_file_with_a_picture_still_opens() {
        let doc = Document::new("Box");
        let plain = doc.to_json();
        let text = put(&plain, Some("iVBORw0KGgo="));
        assert_eq!(of(&text), Some("iVBORw0KGgo="));
        assert!(text.lines().nth(1).unwrap().starts_with("  \"preview\": \"iVBOR"), "the thumbnailer reads the second line");
        assert!(Document::from_json(&text).unwrap() == doc);
        // Replaced, not added again; and taken out again.
        let again = put(&text, Some("AAAA"));
        assert_eq!((of(&again), again.matches("\"preview\"").count()), (Some("AAAA"), 1));
        assert_eq!(put(&again, None), plain);
        assert_eq!(of(&plain), None);

        let d = Drawing::new("Sheet");
        let text = put(&d.to_json(&doc), Some("AAAA"));
        assert!(Drawing::from_json(&text).unwrap().0 == d);
        let a = Assembly::new("Asm");
        assert!(Assembly::from_json(&put(&a.to_json(), Some("AAAA"))).unwrap() == a);
    }

    #[test]
    fn a_file_without_a_picture_gets_one() {
        let dir = std::env::temp_dir().join(format!("mendy-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.mendy");
        let plain = Document::new("a").to_json();
        std::fs::write(&path, &plain).unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        assert!(missing(&path));
        // Nothing to see yet: the file stays as it is.
        assert!(!add(&path, &Shot::Now(None)) && !add(&path, &Shot::Later));
        assert!(add(&path, &Shot::Now(Some("AAAA".into()))));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!((of(&text), put(&text, None)), (Some("AAAA"), plain));
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), old);
        // One that has a picture keeps it; no file, or another kind, is let be.
        assert!(!missing(&path) && !add(&path, &Shot::Now(Some("BBBB".into()))));
        std::fs::write(&path, "[]").unwrap();
        assert!(!missing(&path) && !missing(&dir.join("none.mendy")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_picture_that_comes_later() {
        let dir = std::env::temp_dir().join(format!("mendy-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.mendy");
        let plain = Document::new("a").to_json();
        // The old picture stays while there is no new one.
        std::fs::write(&path, put(&plain, Some("AAAA"))).unwrap();
        let text = with(&plain, &Shot::Later, &path);
        assert_eq!(of(&text), Some("AAAA"));
        std::fs::write(&path, &text).unwrap();
        let waits = || Waiting { path: path.clone(), sum: sum(text.as_bytes()) };
        finish(waits(), &Shot::Now(Some("BBBB".into())));
        assert_eq!(of(&std::fs::read_to_string(&path).unwrap()), Some("BBBB"));
        // Changed by another program meanwhile: left alone.
        finish(waits(), &Shot::Now(Some("CCCC".into())));
        assert_eq!(of(&std::fs::read_to_string(&path).unwrap()), Some("BBBB"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
