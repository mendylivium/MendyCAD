//! The kernel the app uses: OpenCASCADE (`mendy-kernel`, the features on
//! `cadrum`). With the feature `own` our own (`mendy-kernel-brep`, the very
//! same features on `mendy-brep`), which is still being worked on, is in the
//! program as well and can be chosen with [`set_engine`]: a part that it
//! cannot build is built whole by OpenCASCADE, never half by each. Built
//! without the feature `occt`, the program has ours alone.

#[cfg(feature = "occt")]
pub use mendy_kernel::*;
#[cfg(all(feature = "own", not(feature = "occt")))]
pub use mendy_kernel_brep::*;
#[cfg(not(any(feature = "occt", feature = "own")))]
compile_error!("choose a kernel: the feature `occt`, `own` or both");

#[cfg(all(feature = "occt", feature = "own"))]
mod both;
#[cfg(all(feature = "occt", feature = "own"))]
pub use both::{Kernel, Lent};
#[cfg(all(feature = "occt", feature = "own"))]
pub mod assembly {
    pub use crate::both::Whole;
    pub use mendy_kernel::assembly::{Label, compose, part_key};
}

#[cfg(all(feature = "occt", feature = "own"))]
pub mod extra {
    pub use crate::both::Bodies;
    pub use mendy_kernel::extra::*;
}

/// Which kernel builds models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Engine {
    #[default]
    OpenCascade,
    /// Our own, where it can.
    Mendy,
}

static ENGINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `MENDY_KERNEL=brep` or `occt` in the environment: that one, whatever the
/// options say (for tests).
fn told() -> Option<Engine> {
    static TOLD: std::sync::OnceLock<Option<Engine>> = std::sync::OnceLock::new();
    *TOLD.get_or_init(|| match std::env::var("MENDY_KERNEL").as_deref() {
        Ok("brep") => Some(Engine::Mendy),
        Ok("occt") => Some(Engine::OpenCascade),
        _ => None,
    })
}

/// Choose the kernel that models are built with from now on.
pub fn set_engine(e: Engine) {
    ENGINE.store(e == Engine::Mendy, std::sync::atomic::Ordering::Relaxed);
}

pub fn engine() -> Engine {
    if !has_choice() {
        return if cfg!(feature = "occt") { Engine::OpenCascade } else { Engine::Mendy };
    }
    told().unwrap_or(if ENGINE.load(std::sync::atomic::Ordering::Relaxed) { Engine::Mendy } else { Engine::OpenCascade })
}

/// Which kernel built this model and, if ours could not, why. Nothing when
/// OpenCASCADE was chosen anyway.
#[cfg(all(feature = "occt", feature = "own"))]
pub fn built_by(k: &Kernel) -> Option<String> {
    k.built_by()
}

#[cfg(not(all(feature = "occt", feature = "own")))]
pub fn built_by(_: &Kernel) -> Option<String> {
    None
}

/// As in `mendy_kernel`, for both kernels.
#[cfg(all(feature = "occt", feature = "own"))]
pub fn stop(yes: bool) {
    mendy_kernel::stop(yes);
    mendy_kernel_brep::stop(yes);
}

static WORKERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many threads models are built on, at most: the features of a part by
/// all of them together, the parts of an assembly each by one.
pub fn set_workers(n: usize) {
    WORKERS.store(n, std::sync::atomic::Ordering::Relaxed);
    #[cfg(feature = "own")]
    mendy_kernel_brep::set_workers(n);
}

/// (`MENDY_WORKERS` in the environment, for measuring: that many.)
pub fn workers() -> usize {
    if let Some(n) = std::env::var("MENDY_WORKERS").ok().and_then(|n| n.parse().ok()) {
        return n;
    }
    match WORKERS.load(std::sync::atomic::Ordering::Relaxed) {
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
        n => n,
    }
}

/// Are both kernels in this program?
pub const fn has_choice() -> bool {
    cfg!(all(feature = "occt", feature = "own"))
}
