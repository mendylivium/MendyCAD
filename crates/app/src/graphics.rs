//! Which graphics interface the window is drawn with, on Windows.
//!
//! The Vulkan driver of some older Intel graphics takes the program down as
//! it starts, inside the driver, where nothing can be caught. So a file says
//! that a start is under way; found left behind by one that never finished,
//! DirectX 12 is used from then on. `WGPU_BACKEND` goes before both.

use std::path::Path;

const STARTING: &str = "starting";
const CHOSEN: &str = "graphics.txt";
const OTHER: &str = "dx12";

/// Before anything is drawn.
pub fn start() {
    let Some(dir) = crate::recent::dir().filter(|_| cfg!(windows) && std::env::var_os("WGPU_BACKEND").is_none()) else { return };
    if choose(&dir) {
        // SAFETY: no other thread runs yet.
        unsafe { std::env::set_var("WGPU_BACKEND", OTHER) };
    }
}

/// Is it to be DirectX 12? Notes that a start is under way.
fn choose(dir: &Path) -> bool {
    let _ = std::fs::create_dir_all(dir);
    let (mark, chosen) = (dir.join(STARTING), dir.join(CHOSEN));
    if std::fs::read_to_string(&chosen).is_ok_and(|t| t.trim() == OTHER) {
        return true;
    }
    let failed = mark.exists();
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // For this program alone, as long as it runs: another one that is
        // starting at the same time has not failed.
        open.share_mode(0);
    }
    let Ok(file) = open.open(&mark) else { return false };
    if failed {
        let _ = std::fs::write(&chosen, OTHER);
        drop(file);
        let _ = std::fs::remove_file(&mark);
        return true;
    }
    *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    false
}

static HELD: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// The window is drawn: the start went well.
pub fn started() {
    if let Some(dir) = crate::recent::dir() {
        done(&dir);
    }
}

fn done(dir: &Path) {
    if HELD.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
        let _ = std::fs::remove_file(dir.join(STARTING));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_that_failed_changes_the_interface() {
        let dir = std::env::temp_dir().join(format!("mendy-graphics-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Two that went well.
        for _ in 0..2 {
            assert!(!choose(&dir));
            done(&dir);
        }
        // One that did not come to its end: the other one from then on.
        assert!(!choose(&dir));
        *HELD.lock().unwrap() = None;
        assert!(choose(&dir) && choose(&dir));
        done(&dir);
        assert!(choose(&dir) && !dir.join(STARTING).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
