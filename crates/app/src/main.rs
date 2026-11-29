//! Mendy CAD — a SolidWorks-style parametric part modeler.

// No console window in the released program on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod camera;
mod commands;
mod equations_ui;
mod evaluate;
mod extra_ui;
mod home;
mod icons;
mod part_mode;
mod scene;
mod sketch_mode;
mod state;
#[cfg(test)]
mod tests;
mod titlebar;
mod ui;
mod view;

use bevy::prelude::*;
use bevy::window::{PresentMode, WindowResolution};
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

use commands::KernelRes;

fn main() {
    App::new()
        .insert_resource(ClearColor(Color::srgb(0.9, 0.92, 0.95)))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Mendy CAD".into(),
                // Ties the window to mendy-cad.desktop, hence to its icon.
                name: Some("mendy-cad".into()),
                // The menu bar is the title bar (see `titlebar`).
                decorations: false,
                resolution: WindowResolution::new(1600, 950),
                present_mode: PresentMode::AutoVsync,
                ..default()
            }),
            // We ask about unsaved changes first (see `close_window`).
            close_when_requested: false,
            ..default()
        }))
        .add_plugins(EguiPlugin::default())
        .init_gizmo_group::<scene::Overlay>()
        .init_gizmo_group::<scene::Dashed>()
        .insert_non_send(KernelRes(mendy_kernel::Kernel::new()))
        .init_resource::<state::Cad>()
        .init_resource::<ui::UiLayout>()
        .init_resource::<view::ViewInfo>()
        .init_resource::<scene::SceneCache>()
        .init_resource::<sketch_mode::SnapViz>()
        .init_resource::<sketch_mode::DimLabels>()
        .init_resource::<sketch_mode::ClickTimer>()
        .add_systems(Startup, (camera::spawn_camera, scene::setup_scene))
        .add_systems(EguiPrimaryContextPass, (ui::setup_style.run_if(run_once), ui::ui_system).chain())
        .add_systems(
            Update,
            (
                camera::update_viewport,
                part_mode::apply_view_requests,
                camera::navigate,
                view::update_view_info,
                part_mode::shortcuts,
                sketch_mode::sketch_input,
                part_mode::part_input,
                commands::rebuild_system,
                scene::sync_meshes,
                scene::draw_scene,
                body_color,
            )
                .chain(),
        )
        .add_systems(Update, (debug_automation, close_window, titlebar::window_icon))
        .run();
}

/// Apply the document appearance color to the body material.
fn body_color(cad: Res<state::Cad>, q: Query<&MeshMaterial3d<StandardMaterial>, With<scene::BodyMesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    if !cad.is_changed() {
        return;
    }
    let Ok(h) = q.single() else { return };
    // Analysis colors must not be tinted.
    let [r, g, b] = if cad.eval.tri_colors.is_empty() { cad.doc.color } else { [1.0; 3] };
    if let Some(mut m) = mats.get_mut(&h.0) {
        let c = Color::srgb(r, g, b);
        if m.base_color != c {
            m.base_color = c;
        }
    }
}

/// Test hooks: `MENDY_OPEN=<file.mendy>` loads a part at startup,
/// `MENDY_VIEW=iso|front|top|right`, `MENDY_SKETCH=<feature name>` opens a
/// sketch for editing, and `MENDY_SCREENSHOT=<png>` saves a screenshot after a
/// few frames and exits.
fn debug_automation(mut commands: Commands, mut frame: Local<u32>, mut shot: Local<Option<f64>>, time: Res<Time>, mut cad: ResMut<state::Cad>, mut exit: MessageWriter<AppExit>) {
    use bevy::render::view::screenshot::{Screenshot, save_to_disk};
    *frame += 1;
    if *frame == 2 {
        if let Ok(path) = std::env::var("MENDY_OPEN") {
            match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| mendy_document::Document::from_json(&s)) {
                Ok(doc) => {
                    cad.home = false;
                    cad.doc = doc;
                    cad.needs_rebuild = true;
                }
                Err(e) => eprintln!("MENDY_OPEN failed: {e}"),
            }
        }
    }
    if *frame == 6 {
        let v = std::env::var("MENDY_VIEW").unwrap_or_default();
        let view = match v.as_str() {
            "front" => Some(camera::StdView::Front),
            "top" => Some(camera::StdView::Top),
            "right" => Some(camera::StdView::Right),
            "iso" => Some(camera::StdView::Isometric),
            _ => None,
        };
        match view {
            Some(v) => cad.view_requests.push(commands::ViewRequest::Std(v)),
            None if std::env::var("MENDY_OPEN").is_ok() => cad.view_requests.push(commands::ViewRequest::Fit),
            None => {}
        }
        if let Ok(name) = std::env::var("MENDY_SKETCH") {
            if let Some(id) = cad.doc.features.iter().find(|f| f.name == name).map(|f| f.id) {
                commands::edit_sketch(&mut cad, id);
            }
        }
        if let Ok(name) = std::env::var("MENDY_SELECT") {
            if let Some(id) = cad.doc.features.iter().find(|f| f.name == name).map(|f| f.id) {
                cad.selection = vec![state::Sel::Feature(id)];
            }
        }
        // Offset preview: MENDY_OFFSET=<entity index>
        if let Some(e) = std::env::var("MENDY_OFFSET").ok().and_then(|v| v.parse().ok()) {
            ui::set_tool(&mut cad, state::SketchTool::Offset);
            if let Some(s) = &mut cad.sketch {
                s.ts.offset_pick = Some(e);
                s.ts.offset_side = Some(mendy_document::DVec2::ZERO);
            }
        }
        if let Ok(c) = std::env::var("MENDY_CMD") {
            let cmd = match c.as_str() {
                "fillet" => Some(state::CadCmd::Fillet),
                "extrude" => Some(state::CadCmd::ExtrudeBoss),
                "cut" => Some(state::CadCmd::ExtrudeCut),
                _ => None,
            };
            if let Some(cmd) = cmd {
                commands::start_command(&mut cad, cmd);
            }
        }
    }
    if let Ok(path) = std::env::var("MENDY_SCREENSHOT") {
        let delay: f64 = std::env::var("MENDY_DELAY").ok().and_then(|v| v.parse().ok()).unwrap_or(8.0);
        let t = time.elapsed_secs_f64();
        if shot.is_none() && *frame > 30 && t > delay {
            *shot = Some(t);
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        }
        if shot.is_some_and(|s| t > s + 3.0) {
            exit.write(AppExit::Success);
        }
    }
}

fn close_window(mut req: MessageReader<bevy::window::WindowCloseRequested>, mut cad: ResMut<state::Cad>, mut exit: MessageWriter<AppExit>) {
    if req.read().count() > 0 && commands::confirm_discard(&mut cad) {
        exit.write(AppExit::Success);
    }
}
