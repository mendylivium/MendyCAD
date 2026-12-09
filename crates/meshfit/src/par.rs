//! A little data parallelism, with results in the order a serial loop would give them, so that no pool and no
//! number of threads ever changes an answer.
//!
//! Natively the work runs on rayon, in whatever pool the caller runs it in: `pool.install(|| auto_paint(..))` paints
//! on that pool, else on rayon's global one (RAYON_NUM_THREADS, or every core). The library builds no pool and reads
//! no setting: choosing them is the application's. A pool of one thread runs it all on the calling thread, as does
//! WebAssembly, which starts no threads.

/// `(0..n).map(f)`, spread over the current pool's threads; results in index order.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn par_map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    use rayon::prelude::*;
    if n <= 1 || rayon::current_num_threads() <= 1 {
        return (0..n).map(f).collect();
    }
    (0..n).into_par_iter().map(&f).collect()
}

/// `(0..n).map(f)` (WebAssembly: on the calling thread).
#[cfg(target_arch = "wasm32")]
pub(crate) fn par_map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    (0..n).map(f).collect()
}
