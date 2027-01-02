//! Mendy CAD — a SolidWorks-style parametric part modeler.

mod assembly;
mod bodies;
mod camera;
mod choice;
mod chords;
#[cfg(not(target_arch = "wasm32"))]
mod capture;
mod commands;
mod compact;
mod config_ui;
mod connect_ui;
mod contours;
mod cursor;
mod cut;
mod dim_tags;
mod history;
mod about;
mod donate;
mod drawing;
mod equations_ui;
mod evaluate;
mod extra_ui;
mod field_eq;
mod hardware;
mod search;
mod topbar;
mod font_pick;
mod glb;
mod home;
mod icons;
mod loader;
mod mac;
#[cfg(not(target_arch = "wasm32"))]
pub mod mcp;
#[cfg(not(target_arch = "wasm32"))]
pub mod ai;
#[cfg(not(target_arch = "wasm32"))]
mod updater;
mod part_mode;
mod pattern_ui;
mod perf;
pub mod preview;
pub mod platform;
mod stored;
pub mod import_ui;
pub mod looks;
pub mod looks_ui;
pub mod photo;
pub mod lang;
pub mod prefs;
mod prompt;
pub mod print;
pub mod prefs_ui;
pub mod profiles;
pub mod units;
pub mod reader;
mod recent;
mod remember;
mod repair_ui;
mod scene;
mod picture_ui;
mod plugins;
#[cfg(not(target_arch = "wasm32"))]
mod plugin_store;
mod select;
mod shortcuts;
mod screen_keys;
mod side;
mod tabs;
mod tablet;
mod sim;
mod cam;
mod sketch_mode;
mod sketch3d;
mod spline_ui;
mod splash;
mod state;
#[cfg(not(target_arch = "wasm32"))]
mod graphics;
#[cfg(not(target_arch = "wasm32"))]
mod surface;
#[cfg(test)]
mod relation_tests;
#[cfg(test)]
mod tests;
mod theme;
mod titlebar;
mod touch;
mod ui;
mod view;
mod view_aids;
mod view_selector;
mod weld_profiles;
mod weld_ui;

use bevy::prelude::*;
use bevy::window::{PresentMode, WindowResolution};
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

use commands::KernelRes;

pub fn run() {
    #[cfg(not(target_arch = "wasm32"))]
    graphics::start();
    // Font files added before (in the browser they come with its kept files).
    font_pick::load_kept();
    // The desktop's splash box: its dark from the first frame.
    let clear = if splash::CARD { Color::srgb_u8(20, 26, 34) } else { Color::srgb_u8(splash::BACK[0], splash::BACK[1], splash::BACK[2]) };
    App::new()
        .insert_resource(ClearColor(clear))
        .add_plugins(quiet(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Mendy CAD".into(),
                // Ties the window to mendy-cad.desktop, hence to its icon.
                name: Some("mendy-cad".into()),
                // In the browser: the canvas to draw on, as big as the page.
                canvas: platform::WEB.then(|| "#view".into()),
                fit_canvas_to_parent: true,
                // The menu bar is the title bar (see `titlebar`).
                decorations: mac::MAC,
                // On a Mac with the system's three buttons, which lie on it.
                fullsize_content_view: mac::MAC,
                titlebar_transparent: mac::MAC,
                titlebar_show_title: !mac::MAC,
                // The browser replaces it by the size of the page, but draws a
                // first frame with it: times the pixel ratio of a phone, it
                // must not exceed the largest texture (4096 on some).
                resolution: if platform::WEB { WindowResolution::new(320, 480) } else { WindowResolution::new(splash::BOX.0 as u32, splash::BOX.1 as u32) },
                // The splash box first (desktop): small, in the middle.
                position: bevy::window::WindowPosition::Centered(bevy::window::MonitorSelection::Primary),
                present_mode: PresentMode::AutoVsync,
                ..default()
            }),
            // We ask about unsaved changes first (see `close_window`).
            close_when_requested: false,
            ..default()
        })))
        .add_plugins(EguiPlugin::default())
        .init_gizmo_group::<scene::Overlay>()
        .init_gizmo_group::<view_aids::FloorGrid>()
        .init_gizmo_group::<view_aids::FloorAxes>()
        .init_gizmo_group::<scene::Dashed>()
        .init_gizmo_group::<scene::Behind>()
        .init_gizmo_group::<scene::Dims>()
        .init_gizmo_group::<scene::BehindDashed>()
        .insert_non_send(KernelRes::new())
        .init_resource::<state::Cad>()
        .init_resource::<ui::UiLayout>()
        .init_resource::<view::ViewInfo>()
        .init_resource::<touch::TouchNav>()
        .init_resource::<scene::SceneCache>()
        .init_resource::<sketch_mode::SnapViz>()
        .init_resource::<sketch_mode::DimLabels>()
        .init_resource::<sketch_mode::ClickTimer>()
        .add_systems(First, units::sync)
        .add_systems(PreUpdate, part_mode::keypad.after(bevy::input::InputSystems).after(chords::hold))
        .add_systems(PreUpdate, screen_keys::catch.after(bevy_egui::EguiPreUpdateSet::ProcessInput).before(bevy_egui::EguiPreUpdateSet::BeginPass))
        .add_plugins((looks::plugin, chords::plugin))
        .init_resource::<perf::Motion>()
        .add_systems(Update, (perf::detect, perf::watch.after(camera::navigate), perf::light_edges.after(perf::watch)))
        .add_systems(Update, (prefs::apply, view_aids::floor_grid, import_ui::dropped, import_ui::poll, import_ui::poll_convert, plugins::system, plugins::points::draw))
        .add_systems(Startup, (camera::spawn_camera, scene::setup_scene, tablet::spawn_lens))
        .add_systems(Update, tablet::lens.after(camera::navigate).after(view::update_view_info))
        .add_systems(EguiPrimaryContextPass, (ui::setup_style.run_if(run_once), ui::ui_system).chain())
        .add_systems(PostUpdate, theme::darken.after(bevy_egui::EguiPostUpdateSet::ProcessOutput).before(bevy_egui::EguiPostUpdateSet::PostProcessOutput))
        .add_systems(
            Update,
            (
                platform::receive,
                tablet::keys,
                touch::touch_input,
                camera::update_viewport,
                assembly::tick,
                assembly::record,
                part_mode::apply_view_requests,
                camera::navigate,
                view::update_view_info,
                part_mode::shortcuts,
                sketch_mode::sketch_input,
                part_mode::part_input,
                assembly::assembly_input,
                commands::rebuild_system,
                recent::update,
                (scene::pieces::sync_pieces, scene::sync_meshes, scene::sync_edges, scene::sync_moving).chain(),
                scene::sync_ghost,
                scene::sync_springs,
                (scene::draw_scene, camera::draw_pivot).chain(),
                body_color,
            )
                .chain(),
        )
        .add_systems(Update, (print::system, (cam::system, cam::fixtures, cam::tiles).chain()).after(commands::rebuild_system))
        .add_systems(Update, (debug_automation, close_window, platform::keep_work))
        .add_plugins((desktop_only, splash::plugin))
        .run();
}

/// Without sound: there is none, and opening the device can hang.
fn quiet(plugins: bevy::app::PluginGroupBuilder) -> bevy::app::PluginGroupBuilder {
    #[cfg(not(target_arch = "wasm32"))]
    return plugins.disable::<bevy::audio::AudioPlugin>();
    #[cfg(target_arch = "wasm32")]
    plugins
}

fn desktop_only(_app: &mut App) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use bevy::winit::{UpdateMode, WinitSettings};
        // Draw when something happens, rather than all the time. Ten times a
        // second regardless, for what notices changes by looking.
        // Without a pause while the splash is shown: its small window may
        // not have the focus, and would get a frame twice a second.
        _app.insert_resource(WinitSettings { focused_mode: UpdateMode::Continuous, unfocused_mode: UpdateMode::Continuous });
        _app.add_systems(Update, (titlebar::window_icon, stay_awake, calm_down));
        // The frame rate limit of the performance profile.
        _app.add_systems(Last, perf::pace);
        _app.add_plugins(mcp::plugin);
        _app.add_plugins(surface::plugin);
        #[cfg(target_os = "macos")]
        _app.add_plugins(mac::plugin);
        // An update downloaded and agreed to is installed as the program closes.
        _app.add_systems(Last, (updater::on_exit, platform::forget_kept));
        // Filming the window for the website (MENDY_CAPTURE).
        _app.add_systems(Update, capture::film);
        _app.add_systems(bevy_egui::EguiPrimaryContextPass, capture::overlay.after(ui::ui_system));
    }
}

/// Once the splash is gone: draw when something happens, rather than all the
/// time. Ten times a second regardless, for what notices changes by looking.
#[cfg(not(target_arch = "wasm32"))]
fn calm_down(splash: Res<splash::Splash>, mut settings: ResMut<bevy::winit::WinitSettings>, mut done: Local<bool>) {
    use bevy::winit::UpdateMode;
    use std::time::Duration;
    if !*done && splash.stage == splash::Stage::Done {
        *done = true;
        graphics::started();
        // Twice a second when nothing happens (input, a thread's news, what
        // moves and the like wake it at once): ten times was most of the idle CPU.
        *settings = bevy::winit::WinitSettings { focused_mode: UpdateMode::reactive(Duration::from_millis(500)), unfocused_mode: UpdateMode::reactive_low_power(Duration::from_millis(2000)) };
    }
}

/// Keep drawing without a pause while something moves, and shortly after.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn stay_awake(cad: Res<state::Cad>, cams: Query<&camera::CadCamera>, mouse: Res<ButtonInput<MouseButton>>, keys: Res<ButtonInput<KeyCode>>, mut moved: MessageReader<bevy::input::mouse::MouseMotion>, mut wheel: MessageReader<bevy::input::mouse::MouseWheel>, mut left: Local<u32>, mut redraw: MessageWriter<bevy::window::RequestRedraw>) {
    let input = moved.read().count() + wheel.read().count() > 0 || mouse.get_pressed().next().is_some() || keys.get_pressed().next().is_some();
    let busy = cad.lent || cad.loading.is_some() || ai::chat().busy() && cad.ai_open || cad.asm.as_ref().is_some_and(|a| a.moving()) || cad.needs_rebuild || cad.loading.is_some() || !cad.view_requests.is_empty() || cad.pm.as_ref().is_some_and(|p| p.preview_dirty) || cams.iter().any(|c| c.anim.is_some());
    if input || busy {
        *left = 20;
    }
    if *left > 0 {
        *left -= 1;
        redraw.write(bevy::window::RequestRedraw);
    }
}

/// Apply the document appearance color to the body material.
fn body_color(cad: Res<state::Cad>, q: Query<&MeshMaterial3d<StandardMaterial>, With<scene::BodyMesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    if !cad.is_changed() {
        return;
    }
    let Ok(h) = q.single() else { return };
    // Analysis colors must not be tinted.
    let plain = !cad.sim.showing() && !cad.cam.showing() && match &cad.eval.section {
        Some(s) => s.colors.is_empty(),
        None => cad.eval.tri_colors.is_empty() && cad.tint.is_empty() && cad.ghost_tint.is_empty(),
    };
    let [r, g, b] = if plain { cad.doc.color } else { [1.0; 3] };
    if let Some(mut m) = mats.get_mut(&h.0) {
        let c = Color::srgb(r, g, b);
        if m.base_color != c {
            m.base_color = c;
        }
    }
}

/// Test hooks: `MENDY_OPEN=<file.mcpart>` loads a part at startup,
/// `MENDY_VIEW=iso|iso_front|front|top|right`, `MENDY_SKETCH=<feature name>` opens a
/// sketch for editing, and `MENDY_SCREENSHOT=<png>` saves a screenshot after a
/// few frames and exits.
/// The view films and pictures are taken from: isometric, or with
/// MENDY_VIEW=iso_front from the other end and side (+X, +Y, −Z), front, or
/// front_tilt (front, a little from the right and above).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn film_view() -> commands::ViewRequest {
    if std::env::var("MENDY_VIEW").is_ok_and(|v| v == "iso_front") {
        let (x, y) = (bevy::math::DVec3::new(1.0, 0.0, 1.0).normalize(), bevy::math::DVec3::new(-1.0, 2.0, 1.0).normalize());
        return commands::ViewRequest::NormalTo(mendy_document::Frame { origin: bevy::math::DVec3::ZERO, x, y });
    }
    match std::env::var("MENDY_VIEW").unwrap_or_default().as_str() {
        "front" => commands::ViewRequest::Std(camera::StdView::Front),
        // From the front, a little from the right and above.
        "front_tilt" => {
            let x = bevy::math::DVec3::new(1.0, 0.0, -0.35).normalize();
            let up = bevy::math::DVec3::new(0.0, 1.0, -0.3);
            let y = (up - x * up.dot(x)).normalize();
            commands::ViewRequest::NormalTo(mendy_document::Frame { origin: bevy::math::DVec3::ZERO, x, y })
        }
        // From the right side (+X), a little from the front and above:
        // a long model along Z seen along its length.
        "side_tilt" => {
            let x = bevy::math::DVec3::new(0.3, 0.0, -1.0).normalize();
            let toward = bevy::math::DVec3::new(1.0, 0.0, 0.3).normalize();
            let up = bevy::math::DVec3::Y - toward * 0.4;
            let y = (up - x * up.dot(x)).normalize();
            commands::ViewRequest::NormalTo(mendy_document::Frame { origin: bevy::math::DVec3::ZERO, x, y })
        }
        _ => commands::ViewRequest::Std(camera::StdView::Isometric),
    }
}

#[allow(clippy::too_many_arguments)]
fn debug_automation(mut commands: Commands, mut frame: Local<u32>, mut shot: Local<Option<f64>>, mut recorded: Local<(u8, f64)>, mut zoomed: Local<u32>, mut drawn: Local<bool>, time: Res<Time>, mut cad: ResMut<state::Cad>, mut exit: MessageWriter<AppExit>) {
    #[cfg(target_arch = "wasm32")]
    let _ = &mut recorded;
    // MENDY_ZOOM=<k>: once the model is built, it is seen k times nearer
    // than when it just fits (for pictures of the model).
    if let Some(k) = std::env::var("MENDY_ZOOM").ok().and_then(|v| v.parse::<f64>().ok()).filter(|k| *k > 0.0) {
        let ready = cad.loading.is_none() && !cad.needs_rebuild && !cad.lent && *frame > 20;
        if let (true, Some((lo, hi))) = (ready && *zoomed < 2, cad.out.bbox) {
            // Twice: once more after the view has turned to MENDY_VIEW.
            *zoomed += 1;
            // Isometric from the other end and side (+X, +Y, −Z), once the model is there.
            if std::env::var("MENDY_VIEW").is_ok_and(|v| v == "iso_front") {
                cad.view_requests.push(film_view());
            }
            cad.view_requests.push(commands::ViewRequest::Spot((lo + hi) / 2.0, lo.distance(hi) / k));
        }
    }
    // MENDY_RECORD=<file.mp4>: the motion study of the assembly opened, as a
    // video, once it is built (after MENDY_DELAY seconds, 8 if not given).
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(path) = std::env::var("MENDY_RECORD") {
        let delay: f64 = std::env::var("MENDY_DELAY").ok().and_then(|v| v.parse().ok()).unwrap_or(8.0);
        let t = time.elapsed_secs_f64();
        // Each step two seconds after the one before, whenever the model
        // was done: the study's timeline changes the viewport, and the view
        // is fitted to it after that.
        let (step, at) = *recorded;
        let ready = cad.asm.is_some() && cad.loading.is_none() && !cad.needs_rebuild && !cad.lent;
        if step == 0 && t > delay && ready {
            *recorded = (1, t);
            assembly::open_first_study(&mut cad);
        } else if step == 1 && t > at + 2.0 && ready {
            *recorded = (2, t);
            cad.view_requests.push(film_view());
            // Nearer than fitted, if asked.
            if let (Some(k), Some((lo, hi))) = (std::env::var("MENDY_ZOOM").ok().and_then(|v| v.parse::<f64>().ok()).filter(|k| *k > 0.0), cad.out.bbox) {
                cad.view_requests.push(commands::ViewRequest::Spot((lo + hi) / 2.0, lo.distance(hi) / k));
            }
        } else if step == 2 && t > at + 2.0 && ready {
            *recorded = (3, t);
            assembly::record_video(&mut cad, path.into());
        }
    }
    use bevy::render::view::screenshot::{Screenshot, save_to_disk};
    *frame += 1;
    if *frame == 2 {
        // Double-clicked in the file manager.
        if let Some(path) = std::env::args_os().nth(1).filter(|a| !a.to_string_lossy().starts_with('-')) {
            let path = std::path::PathBuf::from(path);
            cad.open_next = Some(std::path::absolute(&path).unwrap_or(path));
        }
        if let Ok(path) = std::env::var("MENDY_OPEN") {
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
            let name = path.rsplit('/').next().unwrap_or_default().to_string();
            commands::part_opened(&mut cad, platform::Opened { pick: platform::Pick::Part, name, path: Some(path.into()), text, bytes: None });
        }
    }
    // MENDY_DRAWING: a drawing of the part once it has opened and built.
    if !*drawn && *frame > 12 && std::env::var("MENDY_DRAWING").is_ok() && cad.loading.is_none() && !cad.needs_rebuild && !cad.lent && cad.out.bbox.is_some() {
        *drawn = true;
        drawing::make(&mut cad);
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
            // Or a new sketch on a standard plane.
            let std = [("Front Plane", mendy_document::StdPlane::Front), ("Top Plane", mendy_document::StdPlane::Top), ("Right Plane", mendy_document::StdPlane::Right)];
            if let Some((_, p)) = std.iter().find(|x| x.0 == name) {
                commands::start_sketch(&mut cad, mendy_document::PlaneRef::Std(*p), state::AfterSketch::None);
            }
        }
        // A picture or a DXF file put into the open sketch, as if picked:
        // MENDY_PICTURE=<file>, MENDY_DXF=<file>.
        for (var, pick) in [("MENDY_PICTURE", platform::Pick::Picture), ("MENDY_DXF", platform::Pick::SketchDxf)] {
            if let Some(path) = std::env::var(var).ok().map(std::path::PathBuf::from) {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                platform::deliver(platform::Opened { pick, name, path: Some(path), text: Ok(String::new()), bytes: None });
            }
        }
        // Intersection Curve in the open sketch: MENDY_INTERSECT=1.
        if std::env::var("MENDY_INTERSECT").is_ok() {
            cad.intersect_now = true;
        }
        // Clearance Verification shown: MENDY_CLEARANCE=<mm>.
        if let Some(c) = std::env::var("MENDY_CLEARANCE").ok().and_then(|v| v.parse().ok()) {
            cad.eval.clearance = true;
            cad.eval.clearance_min = c;
        }
        // A feature opened for editing: MENDY_EDIT=<feature name>.
        if let Ok(name) = std::env::var("MENDY_EDIT") {
            if let Some(id) = cad.doc.features.iter().find(|f| f.name == name).map(|f| f.id) {
                commands::edit_feature(&mut cad, id);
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
                s.ts.offset_picks = vec![e];
            }
        }
        // The AI panel, and its settings: MENDY_AI=1 or MENDY_AI=settings.
        if let Ok(a) = std::env::var("MENDY_AI") {
            cad.ai_open = true;
            cad.ai_settings = a == "settings";
        }
        // The Design Library: MENDY_HW=1, or =smart for Smart Fasteners.
        if let Ok(h) = std::env::var("MENDY_HW") {
            crate::hardware::open(&mut cad, h == "smart");
        }
        // Text in the chat box, to be sent with a click: MENDY_AI_TEXT.
        if let Ok(t) = std::env::var("MENDY_AI_TEXT") {
            cad.ai_open = true;
            cad.ai_text = t;
        }
        // The window that asks for the slicer: MENDY_PRINT=1.
        if std::env::var("MENDY_PRINT").is_ok() {
            crate::print::request(&mut cad, vec![]);
        }
        if let Ok(c) = std::env::var("MENDY_CMD") {
            let cmd = match c.as_str() {
                "fillet" => Some(state::CadCmd::Fillet),
                "extrude" => Some(state::CadCmd::ExtrudeBoss),
                "cut" => Some(state::CadCmd::ExtrudeCut),
                // Any other, by its title.
                title => {
                    use mendy_document::extra::ExtraKind as X;
                    use state::CadCmd as C;
                    let extras = [X::Combine, X::DeleteBody, X::Scale, X::Rib, X::Thread, X::SketchPattern, X::CurvePattern, X::Axis, X::PlaneAngle, X::PlaneMid, X::PlaneNormal, X::Curve, X::TaperHelix, X::FillPattern, X::Wrap, X::Indent, X::SurfaceExtrude, X::DeleteFace, X::Thicken, X::SheetBase, X::EdgeFlange, X::SketchedBend, X::MiterFlange, X::Jog, X::Form, X::LoftedBend, X::Flex, X::Draft, X::SplitLine, X::RefPoint, X::ConnectPoint, X::PlaneThrough, X::CoordSys, X::Member, X::TrimExtend, X::Gusset, X::EndCap, X::Sketch3d, X::MountingBoss, X::SnapHook, X::Vent, X::LipGroove, X::MoveFace, X::ProjectedCurve, X::Dome, X::TabSlot, X::SweptFlange, X::ClosedCorner, X::SheetGusset, X::Unfold, X::Fold, X::ConvertSheet, X::TablePattern, X::VariablePattern, X::Cavity, X::CurveRefs, X::Composite, X::BoundaryBoss, X::BoundaryCut, X::Intersect, X::Hem, X::InsertPart, X::WeldBead].into_iter().chain(mendy_document::extra::SurfOp::ALL.map(X::Surf)).map(C::Extra);
                    [C::RevolveBoss, C::RevolveCut, C::Chamfer, C::Shell, C::Split, C::CopyBody, C::Helix, C::SweepBoss, C::SweepCut, C::LoftBoss, C::LoftCut, C::HoleWizard, C::Mirror, C::LinearPattern, C::CircularPattern, C::RefPlane].into_iter().chain(extras).find(|c| c.title() == title)
                }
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
    if req.read().count() == 0 {
        return;
    }
    // Work that can be stopped is stopped, so that what is asked is seen.
    if let Some(w) = cad.loading.as_ref().and_then(|l| l.watch.clone()) {
        w.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        cad.loading = None;
    }
    if commands::confirm_discard(&mut cad, prompt::Next::Quit) {
        exit.write(AppExit::Success);
    }
}
