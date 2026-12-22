pub mod edge;
pub mod face;
// cxx bridge to the OCCT wrapper; the file lives at src/ffi.rs next to
// src/ffi.h / src/ffi.cpp, mounted here to stay crate-internal.
#[path = "../ffi.rs"]
mod ffi;
pub mod io;
pub mod solid;
mod surface;

/// A fault within a call on purpose (a null pointer, or a stack run out), to
/// test that it comes back as an error (`src/guard.h`).
#[doc(hidden)]
pub fn fault_on_purpose(overflow: bool) -> Result<(), String> {
	ffi::fault_on_purpose(overflow).map_err(|e| e.to_string())
}
