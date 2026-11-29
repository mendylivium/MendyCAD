//! Mendy CAD — a SolidWorks-style parametric part modeler.

// No console window in the released program on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    mendy_app::run();
}
