//! Help > About, which a click on the version opens as well: which version
//! this is, whether a newer one is out, and the update to it.

use bevy_egui::egui::{self, Color32, RichText, vec2};

use crate::state::Cad;

const SITE: &str = "https://cad.mendyfi.site";
const SOURCE: &str = "https://github.com/mendylivium/MendyCAD";
const ICON: &[u8] = include_bytes!("../assets/icon.png");

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    // (The question about unsaved work comes before an update, alone.)
    #[cfg(not(target_arch = "wasm32"))]
    crate::updater::tick(cad);
    if !cad.about || cad.prompt.is_some() {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let busy = crate::updater::busy();
    #[cfg(target_arch = "wasm32")]
    let busy = false;
    let (mut close, mut keys) = (false, false);
    crate::prompt::modal(ctx, "about", "About Mendy CAD", 420.0, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), egui::Sense::hover());
            if let Some(t) = crate::home::picture(ui.ctx(), "about_icon", ICON) {
                ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(RichText::new("Mendy CAD").size(20.0).strong());
                ui.label(RichText::new(format!("Version {}{}", crate::topbar::ours(), if crate::platform::WEB { ", in the browser" } else { "" })).size(13.5));
                ui.label(RichText::new("Design freely. Build precisely.").weak());
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(2.0);
        if crate::platform::WEB {
            ui.add(egui::Label::new("The page is always the newest version. The desktop program is faster and saves to your folders.").wrap());
        }
        #[cfg(not(target_arch = "wasm32"))]
        crate::updater::section(ui);
        ui.add_space(2.0);
        ui.separator();
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            for (text, url) in [("Website", SITE.to_string()), ("Source code", SOURCE.to_string()), ("What is new", format!("{SOURCE}/releases")), ("License", format!("{SOURCE}/blob/master/LICENSE.txt"))] {
                if ui.link(text).on_hover_text(&url).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                ui.add_space(6.0);
            }
        });
        ui.add(egui::Label::new(RichText::new("Copyright © mendylivium. Free software under the GNU General Public License, version 3. It comes without any warranty.").size(11.5).weak()).wrap());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            keys = crate::prompt::button(ui, "Keyboard Shortcuts…", false);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // (While it downloads there is Cancel.)
                ui.add_enabled_ui(!busy, |ui| close = crate::prompt::button(ui, "Close", false));
            });
        });
    });
    if keys {
        cad.shortcuts = true;
    }
    if !busy && (close || keys || ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
        cad.about = false;
    }
}

/// Help > Keyboard Shortcuts.
pub fn shortcuts(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.shortcuts {
        return;
    }
    let mut open = true;
    egui::Window::new("Keyboard Shortcuts").default_pos(egui::pos2(300.0, 210.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        egui::Grid::new("keys").striped(true).show(ui, |ui| {
            for (k, d) in [
                ("Middle drag", "Rotate"),
                ("Ctrl + middle drag", "Pan"),
                ("Shift + middle drag / wheel", "Zoom"),
                ("Alt + middle drag", "Roll"),
                ("Arrows / Shift+Arrows", "Rotate 15° / 90°"),
                ("F", "Zoom to Fit"),
                ("Space", "Orientation"),
                ("Ctrl+1..7", "Front, Back, Left, Right, Top, Bottom, Iso"),
                ("Ctrl+8", "Normal To (again: from the other side)"),
                ("S", "Shortcut bar"),
                ("A (while drawing a line)", "Switch between line and tangent arc"),
                ("Enter", "Repeat last command"),
                ("Esc", "Cancel / end chain"),
                ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
                ("Ctrl+B / Ctrl+Q", "Rebuild / Force rebuild"),
                ("Z / Shift+Z", "Zoom out / in"),
            ] {
                ui.label(egui::RichText::new(k).monospace());
                ui.label(d);
                ui.end_row();
            }
        });
    });
    if !open {
        cad.shortcuts = false;
    }
}
