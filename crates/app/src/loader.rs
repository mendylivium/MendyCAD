//! A long build on another thread (desktop): the kernel is lent to it while a
//! file is built, so that the window keeps drawing, the progress moves and
//! Cancel answers even while one feature takes long. The browser has no
//! threads: there the build goes on a few features per frame (`stage`).

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashSet;
use std::sync::mpsc;

use mendy_document::Document;
use mendy_kernel::{BuildOutput, Kernel};

thread_local! {
    /// The build going on, kept on the thread of the kernel (the systems that
    /// use the kernel run on it).
    static WORKER: std::cell::RefCell<Option<Worker>> = const { std::cell::RefCell::new(None) };
}

thread_local! {
    static NOTE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// What to say when the build ends (a feature skipped); the one before.
pub fn set_note(note: Option<String>) -> Option<String> {
    NOTE.with(|n| std::mem::replace(&mut *n.borrow_mut(), note))
}

/// The build going on, if any.
pub fn with<R>(f: impl FnOnce(&mut Option<Worker>) -> R) -> R {
    WORKER.with(|w| f(&mut w.borrow_mut()))
}

/// A feature longer than this is named in the status bar and the log.
pub const SLOW_MS: f64 = 5000.0;

/// A part or a subassembly of an assembly to build.
pub struct Piece {
    pub id: u32,
    pub slot: mendy_document::assembly::Slot,
    pub flip: bool,
}

pub enum Msg {
    /// Now building: in an assembly the part (its number from 0, of how
    /// many, its name), and the feature (number from 0, of how many, name).
    Step { part: Option<(usize, usize, String)>, feature: (usize, usize, String) },
    /// All is built; the faces, edges and mesh are being worked out.
    Display,
    /// A part of the assembly is built.
    Piece { id: u32, out: BuildOutput },
    /// A subassembly of it is built.
    Shape { id: u32, shape: Box<crate::assembly::Shape> },
    /// A feature took long: where, and how long (ms).
    Slow(String, f64),
    /// A preview worked out (`commands::compute_preview`).
    Preview(Box<crate::commands::PreviewOut>),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Done(mendy_kernel::Lent),
}

pub struct Worker {
    pub rx: mpsc::Receiver<Msg>,
    #[cfg(not(target_arch = "wasm32"))]
    stop: Arc<AtomicBool>,
    /// Features that took long, for when it is done.
    pub slow: Vec<(String, f64)>,
    /// A preview, not a build: shown in the command's panel, not a window.
    pub preview: bool,
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Given up: the thread stops after the feature it is on.
        #[cfg(not(target_arch = "wasm32"))]
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Build the rest of a part on another thread. The kernel is taken (an empty
/// one is left) and comes back with `Msg::Done`. None in the browser.
#[allow(unused_variables)]
pub fn part(kernel: &mut Kernel, doc: Document) -> Option<Worker> {
    #[cfg(target_arch = "wasm32")]
    return None;
    #[cfg(not(target_arch = "wasm32"))]
    Some(spawn(kernel, move |k, tx, stop| {
        let mut doc = doc;
        warm(k, &doc, None, tx, stop)?;
        // Converted entities found on their edges here, as `commands::rebuild`
        // does next (then at once: the kernel remembers the sketches it
        // found right). A sketch that moved builds what follows it again.
        for _ in 0..3 {
            let before = doc.clone();
            k.sync_converted(&mut doc, None);
            if doc == before {
                break;
            }
            warm(k, &doc, None, tx, stop)?;
        }
        tx.send(Msg::Display).ok()?;
        // What `commands::rebuild` asks for next: then found ready.
        let _ = k.rebuild(&doc, None);
        // And what a first right-click on a face asks: the surfaces of each
        // step, so that it is not waited for then.
        k.warm_traces(&doc);
        Some(())
    }))
}

/// Work out a preview on another thread. As `part`.
#[allow(unused_variables)]
pub fn preview(kernel: &mut Kernel, job: crate::commands::PreviewJob) -> Option<Worker> {
    #[cfg(target_arch = "wasm32")]
    return None;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut w = spawn(kernel, move |k, tx, stop| {
            let after = job.result();
            let out = crate::commands::compute_preview(k, job);
            let Some(out) = out else { return Some(()) };
            tx.send(Msg::Preview(Box::new(out))).ok()?;
            // The faces, edges and mesh OK will show, while the preview is
            // looked at.
            if let Some((doc, n)) = after.filter(|_| !stop.load(Ordering::Relaxed)) {
                k.make_ready(&doc, n);
            }
            Some(())
        });
        w.preview = true;
        Some(w)
    }
}

/// Build parts of an assembly on another thread: `before` of `total` are
/// built already. As `part`.
#[allow(unused_variables)]
pub fn assembly(kernel: &mut Kernel, pieces: Vec<Piece>, before: usize, total: usize) -> Option<Worker> {
    #[cfg(target_arch = "wasm32")]
    return None;
    #[cfg(not(target_arch = "wasm32"))]
    Some(spawn(kernel, move |k, tx, stop| {
        // Parts do not depend on each other: several are built at once, and
        // put together here in their order.
        let docs = distinct(&pieces, k);
        let many = mendy_kernel::workers().min(docs.len());
        // (Either kernel: OpenCASCADE builds parts of their own on threads
        // of their own as well, the same as one at a time.)
        if many < 2 {
            return put_together(k, &pieces, before, total, tx, stop, &mut |_, _| ());
        }
        let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let (give, take) = mpsc::channel();
        std::thread::scope(|s| {
            for i in 0..many {
                let (give, docs, next, done, tx) = (give.clone(), &docs, &next, &done, tx.clone());
                let work = move || {
                    while let Some(doc) = docs.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let mut k = Kernel::default();
                        if warm(&mut k, doc, Some((done.load(Ordering::Relaxed), docs.len(), doc.name.clone())), &tx, stop).is_none() {
                            return;
                        }
                        let part = k.build_whole(doc);
                        done.fetch_add(1, Ordering::Relaxed);
                        if give.send((mendy_kernel::assembly::part_key(doc), part)).is_err() {
                            return;
                        }
                    }
                };
                // (Without it the others do more.)
                let _ = std::thread::Builder::new().name(format!("part {i}")).spawn_scoped(s, work);
            }
            drop(give);
            let mut here: HashSet<Option<u64>> = HashSet::new();
            let made = docs.iter().map(|d| mendy_kernel::assembly::part_key(d)).collect::<HashSet<_>>();
            let out = put_together(k, &pieces, before, total, tx, stop, &mut |k, doc| {
                let key = mendy_kernel::assembly::part_key(doc);
                while made.contains(&key) && !here.contains(&key) {
                    // (None are left to come when they were given up.)
                    let Ok((key, part)) = take.recv() else { break };
                    here.insert(key);
                    if let Some(p) = part {
                        k.take(p);
                    }
                }
            });
            k.clear_ready();
            drop(take);
            out
        })
    }))
}

/// The parts in these, down through subassemblies, that are not built yet:
/// each once, in the order they are asked for.
#[cfg(not(target_arch = "wasm32"))]
fn distinct(pieces: &[Piece], k: &Kernel) -> Vec<Arc<Document>> {
    fn add(s: &mendy_document::assembly::Slot, depth: u32, k: &Kernel, seen: &mut HashSet<Option<u64>>, out: &mut Vec<Arc<Document>>) {
        match &s.sub {
            None if seen.insert(mendy_kernel::assembly::part_key(&s.doc)) && !k.has_whole(&s.doc) => out.push(s.doc.clone()),
            None => {}
            Some(_) if depth > 16 => {}
            Some(a) => a.parts.iter().filter_map(|p| a.source(p.id)).for_each(|(s, _)| add(s, depth + 1, k, seen, out)),
        }
    }
    let (mut seen, mut out) = (HashSet::new(), vec![]);
    pieces.iter().for_each(|p| add(&p.slot, 0, k, &mut seen, &mut out));
    out
}

/// The parts and subassemblies, one after the other. `wait` is called before
/// each part is asked for: it may come from another thread.
#[cfg(not(target_arch = "wasm32"))]
fn put_together(k: &mut Kernel, pieces: &[Piece], before: usize, total: usize, tx: &mpsc::Sender<Msg>, stop: &Arc<AtomicBool>, wait: &mut dyn FnMut(&mut Kernel, &Document)) -> Option<()> {
    for (i, p) in pieces.iter().enumerate() {
        let (doc, name) = (&p.slot.doc, p.slot.doc.name.clone());
        if p.slot.sub.is_some() {
            for d in distinct(std::slice::from_ref(p), k) {
                wait(k, &d);
            }
            let (tell, halt) = (tx.clone(), stop.clone());
            let each: crate::assembly::Before = Box::new(move |k, doc| warm(k, doc, Some((before + i, total, format!("{name} › {}", doc.name))), &tell, &halt).is_some());
            let shape = crate::assembly::build_piece(k, p.id, &p.slot, p.flip, each);
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            tx.send(Msg::Shape { id: p.id, shape: Box::new(shape) }).ok()?;
            continue;
        }
        wait(k, doc);
        warm(k, doc, Some((before + i, total, name)), tx, stop)?;
        let out = k.assembly_shape(doc, p.flip);
        // Now, while the kernel still holds its features (see
        // `assembly::stage`).
        k.assembly_group(p.id, &[(doc.clone(), mendy_document::assembly::Pose::default(), p.flip)]);
        tx.send(Msg::Piece { id: p.id, out }).ok()?;
    }
    Some(())
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn(kernel: &mut Kernel, work: impl FnOnce(&mut Kernel, &mpsc::Sender<Msg>, &Arc<AtomicBool>) -> Option<()> + Send + 'static) -> Worker {
    mendy_kernel::stop(false);
    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let lent = mendy_kernel::Lent(std::mem::take(kernel));
    let flag = stop.clone();
    // (Large files have much in one another.)
    let spawned = std::thread::Builder::new().name("build".into()).stack_size(64 << 20).spawn(move || {
        let mut k = lent.into_inner();
        // None: given up, or nobody listens any more. The kernel then goes
        // with this thread.
        if work(&mut k, &tx, &flag).is_some() {
            let _ = tx.send(Msg::Done(mendy_kernel::Lent(k)));
        }
        crate::platform::wake();
    });
    if let Err(e) = spawned {
        bevy::log::error!("No thread for the build: {e}");
    }
    Worker { rx, stop, slow: vec![], preview: false }
}

/// The features of `doc` not built yet, one at a time, saying which.
#[cfg(not(target_arch = "wasm32"))]
fn warm(k: &mut Kernel, doc: &Document, part: Option<(usize, usize, String)>, tx: &mpsc::Sender<Msg>, stop: &AtomicBool) -> Option<()> {
    let total = doc.active_len();
    let mut done = k.warmed(doc);
    while done < total {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let name = doc.features[done].name.clone();
        tx.send(Msg::Step { part: part.clone(), feature: (done, total, name.clone()) }).ok()?;
        let began = std::time::Instant::now();
        // For testing (debug builds): MENDY_SLOW_FEATURE=<name> makes that
        // feature take 12 s more.
        #[cfg(debug_assertions)]
        if !doc.features[done].suppressed && std::env::var("MENDY_SLOW_FEATURE").is_ok_and(|n| n == name) {
            for _ in 0..120 {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        k.warm(doc, done + 1);
        let ms = began.elapsed().as_secs_f64() * 1000.0;
        if ms > SLOW_MS {
            let place = part.as_ref().map_or(name.clone(), |p| format!("{name} of {}", p.2));
            tx.send(Msg::Slow(place, ms)).ok()?;
        }
        done += 1;
    }
    Some(())
}

/// "Fillet3 took 12 s", for the slow features of a build.
pub fn slow_note(slow: &[(String, f64)]) -> Option<String> {
    if slow.is_empty() {
        return None;
    }
    let list: Vec<String> = slow.iter().map(|(n, ms)| format!("{n} {:.0} s", ms / 1000.0)).collect();
    Some(format!("Slow to build: {}.", list.join(", ")))
}
