//! Allowing AI programs in, and how to set them up.

use bevy_egui::egui::{self, Color32};

use super::{RUNNING, allowed, server};
use crate::state::Cad;
use std::sync::atomic::Ordering;

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.mcp_open {
        return;
    }
    let mut open = true;
    let exe = std::env::current_exe().map_or("mendy-cad".into(), |p| p.display().to_string());
    egui::Window::new("AI Access (MCP)").default_pos(egui::pos2(300.0, 180.0)).open(&mut open).resizable(false).show(ctx, |ui| {
        ui.set_width(520.0);
        let mut on = allowed();
        if ui.checkbox(&mut on, "Let AI programs on this computer control Mendy CAD").changed() {
            cad.mcp_switch = Some(on);
        }
        let (state, color) = match (RUNNING.load(Ordering::SeqCst), server().error.clone()) {
            (true, _) => ("On. What they do can be undone with Ctrl+Z.".to_string(), Color32::from_rgb(20, 130, 60)),
            (_, Some(e)) => (format!("It could not be started: {e}"), Color32::from_rgb(190, 0, 0)),
            _ => ("Off.".to_string(), Color32::from_rgb(110, 115, 125)),
        };
        ui.label(egui::RichText::new(state).color(color).strong());
        ui.label(egui::RichText::new("They can build and change models, and open, save and export the files you could. Nothing is reachable from the network, but allow only programs you trust.").weak());
        ui.separator();
        ui.label("For Claude Code, run this once:");
        snippet(ui, &format!("claude mcp add mendy-cad -- \"{exe}\" --mcp"));
        ui.add_space(4.0);
        ui.label("For Claude Desktop, Cursor and others, add this to their MCP settings:");
        let json = serde_json::json!({ "mcpServers": { "mendy-cad": { "command": exe, "args": ["--mcp"] } } });
        snippet(ui, &serde_json::to_string_pretty(&json).unwrap_or_default());
        ui.label(egui::RichText::new("If no window is open, they start one, as long as this is on.").weak());
    });
    cad.mcp_open = open;
}

fn snippet(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new().fill(Color32::from_rgb(238, 240, 244)).corner_radius(4).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(text).monospace().size(11.5));
        if ui.small_button("Copy").clicked() {
            ui.ctx().copy_text(text.to_string());
        }
    });
}

/// In the status bar, while AI programs are let in.
pub fn badge(ui: &mut egui::Ui) {
    if !RUNNING.load(Ordering::SeqCst) {
        return;
    }
    let last = server().last.clone().filter(|l| l.1.elapsed().as_secs() < 4);
    let (text, color) = match last {
        Some((what, _)) => (format!("AI: {what}"), Color32::from_rgb(150, 60, 200)),
        None => ("AI access on".to_string(), Color32::from_rgb(110, 115, 125)),
    };
    ui.label(egui::RichText::new(text).size(12.0).color(color));
    ui.separator();
}
