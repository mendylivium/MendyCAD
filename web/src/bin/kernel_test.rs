//! The kernel on its own, to be run by Node.

use wasm_bindgen::prelude::*;

fn main() {
    mendy_web::link_kernel();
    #[cfg(feature = "occt")]
    {
        unsafe extern "C" {
            fn __wasm_call_ctors();
        }
        // SAFETY: made by the linker, and called here only. Without Bevy
        // nothing else runs the constructors of OpenCASCADE.
        unsafe { __wasm_call_ctors() };
    }
}

#[wasm_bindgen]
pub fn report() -> String {
    mendy_web::check().1
}
