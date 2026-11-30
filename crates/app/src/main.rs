//! Mendy CAD — a SolidWorks-style parametric part modeler.

// No console window in the released program on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Started by an AI program: no window, only the way to one.
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        mendy_app::mcp::bridge();
        return;
    }
    mendy_app::run();
}
