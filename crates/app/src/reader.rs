//! STEP and BREP files read by a program of their own: this one, started
//! again without a window. A damaged or very large file can end the reader,
//! by a fault on a thread of OpenCASCADE or for want of memory; then the
//! window stays, with what is open in it, and says why.
//!
//! The file goes to the reader's standard input, which stays open: when it
//! closes, this program is gone and the reader ends as well. The answer is a
//! file (OpenCASCADE writes to the standard output). The reader also builds
//! the part once, as it will be shown, so that a file that can be read but
//! not shown is found out there.

#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::process::{Command, Stdio};

use mendy_document::import::Blob;
use mendy_kernel::import::{self, Imported, Watch};

const EXT: &str = "MENDY_READ_EXT";
const OUT: &str = "MENDY_READ_OUT";

/// What the reader answers with.
#[derive(serde::Serialize, serde::Deserialize)]
struct Answer {
    /// Of the program: another one may be there after an update.
    version: String,
    error: Option<String>,
    data: Blob,
    color: Option<[f32; 3]>,
    bodies: usize,
    surfaces: usize,
    faces: usize,
}

/// Is it read by a program of its own?
pub fn apart(ext: &str) -> bool {
    !crate::platform::WEB && matches!(ext, "step" | "stp" | "brep" | "brp")
}

/// As `import::read_watched`, for the kinds that are `apart`.
pub fn read(ext: &str, bytes: &[u8], fit: Option<f64>, w: &Watch) -> Result<Imported, String> {
    #[cfg(not(any(target_arch = "wasm32", test)))]
    if apart(ext)
        && let Ok(exe) = std::env::current_exe()
    {
        let mut c = Command::new(exe);
        c.arg("--read-file");
        if let Some(r) = ask(c, ext, bytes, w) {
            return r;
        }
    }
    import::read_watched(ext, bytes, fit, w)
}

#[cfg(not(target_arch = "wasm32"))]
fn say(w: &Watch, s: &str) {
    *w.told.lock().unwrap_or_else(|e| e.into_inner()) = s.into();
}

/// Read it with this program. None: it could not be started, or is not the
/// same as this one.
#[cfg(not(target_arch = "wasm32"))]
fn ask(mut c: Command, ext: &str, bytes: &[u8], w: &Watch) -> Option<Result<Imported, String>> {
    let dir = crate::import_ui::Temp::new().ok()?;
    let out = dir.0.join("read.json");
    c.env(EXT, ext).env(OUT, &out);
    c.env("MENDY_KERNEL", if mendy_kernel::engine() == mendy_kernel::Engine::Mendy { "brep" } else { "occt" });
    c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    let mut child = c.spawn().ok()?;
    let mut to = child.stdin.take()?;
    // (Fails when the reader ended already: told below.)
    let _ = to.write_all(&(bytes.len() as u64).to_le_bytes()).and_then(|_| to.write_all(bytes)).and_then(|_| to.flush());
    let ended = loop {
        if w.stopped() {
            let _ = child.kill();
            let _ = child.wait();
            return Some(Err(import::CANCELLED.into()));
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(_) => return None,
        }
        if out.exists() {
            say(w, "Working out how it is shown…");
        }
    };
    drop(to);
    let answer: Option<Answer> = std::fs::read(&out).ok().and_then(|b| serde_json::from_slice(&b).ok());
    if !ended.success() {
        let size = bytes.len() as f64 / 1e6;
        let what = match &answer {
            Some(a) => format!("It was read ({} bodies, {} faces), but working out how to show it failed.", a.bodies, a.faces),
            None => "Reading it failed.".into(),
        };
        bevy::log::error!("The reader of a .{ext} file of {size:.1} MB ended with {ended}. {what}");
        return Some(Err(format!("This file could not be opened. {what}\n\nEither the memory of this computer was not enough for it ({size:.0} MB), or a part of it is damaged. Try to save it with fewer bodies, or in several files.\n\nWhat was open before is not affected.")));
    }
    let a = answer.filter(|a| a.version == env!("CARGO_PKG_VERSION"))?;
    Some(match a.error {
        Some(e) => Err(e),
        None => Ok(Imported { data: a.data, color: a.color, bodies: a.bodies, surfaces: a.surfaces, faces: a.faces }),
    })
}

/// The reader itself: `mendy-cad --read-file`.
#[cfg(not(target_arch = "wasm32"))]
pub fn other_side() {
    // The large stack is for files with much in one another.
    let work = std::thread::Builder::new().name("read".into()).stack_size(256 << 20).spawn(answer).map(|t| t.join());
    std::process::exit(if matches!(work, Ok(Ok(Some(())))) { 0 } else { 1 });
}

#[cfg(not(target_arch = "wasm32"))]
fn answer() -> Option<()> {
    let (ext, out) = (std::env::var(EXT).ok()?, std::path::PathBuf::from(std::env::var_os(OUT)?));
    // When memory runs out it is this program that ends, not the window's.
    #[cfg(target_os = "linux")]
    let _ = std::fs::write("/proc/self/oom_score_adj", "900");
    let mut from = std::io::stdin();
    let mut n = [0; 8];
    from.read_exact(&mut n).ok()?;
    let mut bytes = vec![];
    (&mut from).take(u64::from_le_bytes(n)).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != u64::from_le_bytes(n) {
        return None;
    }
    std::thread::spawn(move || {
        let _ = from.read(&mut [0]);
        std::process::exit(2);
    });
    fault("read");
    let r = import::read(&ext, &bytes);
    drop(bytes);
    let empty = Answer { version: env!("CARGO_PKG_VERSION").into(), error: None, data: Blob::default(), color: None, bodies: 0, surfaces: 0, faces: 0 };
    let a = match r {
        Ok(i) => Answer { data: i.data, color: i.color, bodies: i.bodies, surfaces: i.surfaces, faces: i.faces, ..empty },
        Err(e) => Answer { error: Some(e), ..empty },
    };
    // (Whole at once: that it is there is what tells the window.)
    let part = out.with_extension("part");
    std::fs::write(&part, serde_json::to_vec(&a).ok()?).ok()?;
    std::fs::rename(&part, &out).ok()?;
    if a.error.is_none() {
        fault("show");
        let mut doc = mendy_document::Document::new("read");
        doc.add_feature(mendy_document::FeatureKind::Extra(mendy_document::extra::Extra::Imported { file: String::new(), data: a.data }));
        // (An error it tells is told again in the window.)
        let _ = mendy_kernel::Kernel::new().rebuild(&doc, None);
    }
    Some(())
}

/// For testing (debug builds): MENDY_READ_FAULT=read or show ends the reader
/// there.
#[cfg(not(target_arch = "wasm32"))]
fn fault(_at: &str) {
    #[cfg(debug_assertions)]
    if std::env::var("MENDY_READ_FAULT").is_ok_and(|f| f == _at) {
        std::process::abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not a test of its own: what `reader_ends_alone` starts.
    #[test]
    #[ignore = "started by the test below"]
    fn the_reader() {
        if std::env::var_os(OUT).is_some() {
            other_side();
        }
    }

    fn reader(fault: Option<&str>) -> Command {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "reader::tests::the_reader", "--include-ignored"]);
        if let Some(f) = fault {
            c.env("MENDY_READ_FAULT", f);
        }
        c
    }

    #[test]
    fn reader_ends_alone() {
        // A box, by way of its triangles.
        let mut stl = String::from("solid box\n");
        for axis in 0..3 {
            for side in [0.0, 10.0] {
                let p = |u: f64, v: f64| {
                    let mut p = [side; 3];
                    (p[(axis + 1) % 3], p[(axis + 2) % 3]) = (u, v);
                    p
                };
                let mut c = [p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
                if side == 0.0 {
                    c.reverse();
                }
                for t in [[0, 1, 2], [0, 2, 3]] {
                    stl += "facet normal 0 0 0\nouter loop\n";
                    t.iter().for_each(|i| stl += &format!("vertex {} {} {}\n", c[*i][0], c[*i][1], c[*i][2]));
                    stl += "endloop\nendfacet\n";
                }
            }
        }
        stl += "endsolid box\n";
        let i = import::read("stl", stl.as_bytes()).unwrap_or_else(|e| panic!("{e}"));
        let mut doc = mendy_document::Document::new("box");
        doc.add_feature(mendy_document::FeatureKind::Extra(mendy_document::extra::Extra::Imported { file: String::new(), data: i.data }));
        let mut k = mendy_kernel::Kernel::new();
        k.rebuild(&doc, None);
        let mut step = vec![];
        k.write_step(&mut step).unwrap();
        let w = Watch::default();
        let i = ask(reader(None), "step", &step, &w).unwrap().unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((i.bodies, i.faces, i.surfaces), (1, 6, 0));
        // What it says of a file is passed on.
        assert_eq!(ask(reader(None), "step", b"no", &w).unwrap().err().unwrap(), "This is not a STEP file.");
        // It ends, and only it.
        let e = ask(reader(Some("read")), "step", &step, &w).unwrap().err().unwrap();
        assert!(e.contains("Reading it failed"), "{e}");
        let e = ask(reader(Some("show")), "step", &step, &w).unwrap().err().unwrap();
        assert!(e.contains("1 bodies, 6 faces"), "{e}");
        w.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(ask(reader(None), "step", &step, &w).unwrap().err().unwrap(), import::CANCELLED);
    }
}
