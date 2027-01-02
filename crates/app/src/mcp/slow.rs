//! Checks that take long, asked for by an AI: they go on on other threads
//! with a window that tells how far they are and has Cancel, and the answer
//! comes when they are done. Short ones are answered at once.

use serde_json::Value;

use crate::evaluate::Overlaps;
use crate::plugins::tools::{LATER, SOON, later as of_plugin, waits};
use crate::state::{Cad, Loading};

struct Check {
    what: What,
    watch: mendy_kernel::import::Watch,
}

enum What {
    Overlaps(Overlaps),
    /// The views of a sheet, one after another, and then what is left of
    /// make_drawing; `first`: there was no drawing before.
    Views { args: Value, fresh: bool, first: bool, note: Option<String> },
}

thread_local! {
    /// Triangles of a model whose views are drawn while the window waits.
    static QUICK: std::cell::Cell<usize> = const { std::cell::Cell::new(150_000) };
    static FIRST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CHECK: std::cell::RefCell<Option<Check>> = const { std::cell::RefCell::new(None) };
}

/// check_interference; `LATER` if it takes long and the caller can wait.
pub fn overlaps(cad: &mut Cad, kernel: &mendy_kernel::Kernel) -> Result<Value, String> {
    // Within a batch the next step builds on it.
    if !waits() {
        return Ok(super::tools::overlaps(cad, &kernel.bodies().interference(&Default::default())?));
    }
    let job = Overlaps::start(cad, kernel);
    let begun = std::time::Instant::now();
    while begun.elapsed() < SOON {
        if let Some(v) = job.take(cad) {
            return Ok(super::tools::overlaps(cad, &v?));
        }
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    CHECK.with(|c| *c.borrow_mut() = Some(Check { what: What::Overlaps(job), watch: Default::default() }));
    Err(LATER.into())
}

/// make_drawing begins: does it make the first drawing of this model?
pub fn new_drawing(first: bool) {
    FIRST.set(first);
}

/// The rest of make_drawing, when its sheet is there without the geometry of
/// its views; `LATER` if that takes long and the caller can wait.
pub fn drawing(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel, a: &Value, fresh: bool, note: Option<String>) -> Result<Value, String> {
    if !waits() || cad.out.mesh.tri_face.len() < QUICK.get() {
        return Ok(super::tools::annotated(cad, kernel, a, fresh, note));
    }
    let what = What::Views { args: a.clone(), fresh, first: FIRST.get(), note };
    CHECK.with(|c| *c.borrow_mut() = Some(Check { what, watch: Default::default() }));
    Err(LATER.into())
}

/// The answer that is waited for, when it is there: of a check, or of a
/// plugin.
pub fn later(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel) -> Option<Result<Value, String>> {
    let Some(c) = CHECK.with(|c| c.borrow_mut().take()) else { return of_plugin(cad, kernel) };
    let shown = cad.loading.take();
    if c.watch.stopped() {
        // (A job ends with what is dropped here.)
        if let What::Views { first: true, .. } = c.what {
            (cad.drawing, cad.in_drawing) = (None, false);
        }
        return Some(Err("The user stopped it. Ask them before you start it again.".into()));
    }
    let (title, done, total) = match &c.what {
        What::Overlaps(job) => {
            if let Some(v) = job.take(cad) {
                return Some(v.map(|v| super::tools::told(super::tools::overlaps(cad, &v))));
            }
            let (done, total) = job.far();
            ("Interference Detection", done, total)
        }
        What::Views { args, fresh, note, .. } => {
            let (done, total) = crate::drawing::ahead(cad, kernel);
            if done >= total {
                return Some(Ok(super::tools::told(super::tools::annotated(cad, kernel, args, *fresh, note.clone()))));
            }
            ("Drawing", done, total)
        }
    };
    let since = shown.and_then(|l| l.since).or_else(|| Some(bevy::platform::time::Instant::now()));
    cad.loading = Some(Loading { title: title.into(), done, total, step: if total > 0 { format!("{done} / {total}") } else { String::new() }, since, watch: Some(c.watch.clone()), ..Default::default() });
    CHECK.with(|x| *x.borrow_mut() = Some(c));
    None
}

#[cfg(test)]
pub fn quick(n: usize) {
    QUICK.set(n);
}

/// As Cancel in the window does.
#[cfg(test)]
pub fn cancel() {
    CHECK.with(|c| c.borrow().as_ref().unwrap().watch.stop.store(true, std::sync::atomic::Ordering::Relaxed));
}
