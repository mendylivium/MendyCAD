//! Leave debug info out of the final executable (2 GB otherwise). Done here
//! rather than in the profile so the dependencies need not be recompiled.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg=-Wl,--strip-debug");
    }
}
