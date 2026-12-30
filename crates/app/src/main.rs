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
    // Copy the skills for AI agents into a folder (Claude Code's if none).
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::args().nth(1).as_deref() == Some("--skills") {
        mendy_app::mcp::skills::install_from_command_line(std::env::args().nth(2));
        return;
    }
    // Pictures for the file manager into files that have none.
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::args().nth(1).as_deref() == Some("--pictures") {
        mendy_app::preview::add_from_command_line(std::env::args_os().skip(2).map(Into::into).collect());
        return;
    }
    // Reads one file for the window, so that a fault ends only this.
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::args().nth(1).as_deref() == Some("--read-file") {
        mendy_app::reader::other_side();
        return;
    }
    // Started by the agent of the chat panel.
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::args().nth(1).as_deref() == Some("--mcp-chat") {
        mendy_app::mcp::bridge_for_chat();
        return;
    }
    mendy_app::run();
}
