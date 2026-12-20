//! Work spread over the cores. One pool serves all: however many builds go
//! on at once, no more threads than it has are busy with the pieces of them.
//! (In the browser there are no threads: one after the other.)

#[cfg(not(target_arch = "wasm32"))]
mod pool {
    use std::sync::{Arc, RwLock};
    static POOL: RwLock<Option<Arc<rayon::ThreadPool>>> = RwLock::new(None);

    fn made(n: usize) -> Option<Arc<rayon::ThreadPool>> {
        // (Room for splines of splines: they go deep in debug builds.)
        rayon::ThreadPoolBuilder::new().num_threads(n).stack_size(8 << 20).thread_name(|i| format!("worker {i}")).build().ok().map(Arc::new)
    }
    /// How many threads may work at once; those at work finish first.
    pub fn workers(n: usize) {
        let n = n.max(1);
        let mut p = POOL.write().unwrap_or_else(|e| e.into_inner());
        if p.as_ref().is_none_or(|p| p.current_num_threads() != n) {
            *p = made(n);
        }
    }
    pub(super) fn get() -> Option<Arc<rayon::ThreadPool>> {
        if let Some(p) = &*POOL.read().unwrap_or_else(|e| e.into_inner()) {
            return Some(p.clone());
        }
        workers(std::thread::available_parallelism().map_or(1, |n| n.get()));
        POOL.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub use pool::workers;
#[cfg(target_arch = "wasm32")]
pub fn workers(_: usize) {}

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What is being worked out is wanted no more: operations end as soon as they
/// can, with an error. Until it is taken back (`false`).
pub fn stop(yes: bool) {
    STOP.store(yes, std::sync::atomic::Ordering::Relaxed);
}

pub fn stopped() -> bool {
    STOP.load(std::sync::atomic::Ordering::Relaxed)
}

/// The same for each of many, in their order. Not from within what is made
/// once and kept (a face's trim, its triangles): a thread that waits takes on
/// other work, which may ask for the very same.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spread<T: Sync, R: Send>(all: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use rayon::prelude::*;
    let go = || all.par_iter().with_max_len(1).map(&f).collect();
    if all.len() < 2 {
        return all.iter().map(f).collect();
    }
    if rayon::current_thread_index().is_some() {
        return go();
    }
    match pool::get() {
        Some(p) if p.current_num_threads() > 1 => p.install(go),
        _ => all.iter().map(&f).collect(),
    }
}
#[cfg(target_arch = "wasm32")]
pub(crate) fn spread<T: Sync, R: Send>(all: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    all.iter().map(f).collect()
}
