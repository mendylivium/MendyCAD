//! Mendy CAD — a SolidWorks-style parametric part modeler.

// No console window in the released program on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// What can be asked for on the command line.
#[cfg(not(target_arch = "wasm32"))]
const HELP: &str = "
Usage: mendy-cad [file]             Open the window, with a part, an assembly,
                                    a drawing or a file to import
       mendy-cad --mcp              Let an AI program work with Mendy CAD (MCP over
                                    standard input and output); the window must have
                                    AI access on
       mendy-cad --skills [folder]  Copy the skills for AI agents into a folder
                                    (Claude Code's own if none is given)
       mendy-cad --pictures <files or folders>
                                    Put a preview picture into files without one
       mendy-cad --version          The version
       mendy-cad --help             This text
";

/// The released program has no console on Windows; what it prints goes to
/// the one it was started from.
#[cfg(windows)]
fn console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    // SAFETY: takes a number only; there may be none, which is no harm.
    unsafe {
        AttachConsole(u32::MAX);
    }
}

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(a) = std::env::args().nth(1).filter(|a| matches!(a.as_str(), "--help" | "-h" | "/?" | "--version" | "-V")) {
        #[cfg(windows)]
        console();
        println!("Mendy CAD {}", env!("CARGO_PKG_VERSION"));
        if !matches!(a.as_str(), "--version" | "-V") {
            print!("{HELP}");
        }
        return;
    }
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
