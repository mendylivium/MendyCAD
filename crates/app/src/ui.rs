//! SolidWorks-style user interface: menu bar, CommandManager,
//! FeatureManager design tree, PropertyManager, Heads-up View toolbar,
//! Confirmation Corner, reference triad and status bar.

use bevy::prelude::*;
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Stroke, StrokeKind, pos2, vec2};
use bevy_egui::{EguiContexts, egui::Rect as ERect};
use mendy_document::sketch::{Constraint, DefinitionState, EntityKind};
use mendy_document::*;

use crate::camera::StdView;
use crate::choice::{Pic, choices, flip_button};
use crate::commands::{self, KernelRes, NO_SKETCH, ViewRequest};
use crate::icons::{Badge, Icon, icon_button, paint};
use crate::scene::{dim_geometry, fmt_mm};
use crate::sketch_mode::{self, DimLabels, SnapViz, AutoRel};
use crate::state::*;
use crate::titlebar::{self, TitleBar, WindowControl};
use crate::view::{ViewInfo, visible_planes};

#[derive(Resource, Clone)]
pub struct UiLayout {
    /// Logical-pixel rect of the 3D viewport.
    pub viewport: Rect,
    pub pointer_over_ui: bool,
    /// On the View Selector: nothing behind it is picked, but the view turns.
    pub over_selector: bool,
    pub keyboard_free: bool,
    pub mid_drag_started_in_vp: bool,
}

impl Default for UiLayout {
    fn default() -> Self {
        UiLayout { viewport: Rect::new(0.0, 0.0, 100.0, 100.0), pointer_over_ui: false, over_selector: false, keyboard_free: true, mid_drag_started_in_vp: false }
    }
}

const PANEL_BG: Color32 = Color32::from_rgb(240, 241, 243);
const TREE_BG: Color32 = Color32::from_rgb(250, 250, 251);
pub const ACCENT: Color32 = Color32::from_rgb(0, 102, 204);
pub const HEADER_BG: Color32 = Color32::from_rgb(228, 231, 236);

fn to_rect(r: ERect) -> Rect {
    Rect::new(r.min.x, r.min.y, r.max.x, r.max.y)
}
fn to_pos(v: Vec2) -> Pos2 {
    pos2(v.x, v.y)
}

/// The fonts; again when the language changes.
fn set_fonts(ctx: &egui::Context) {
    // A regular-weight UI font; egui's own is a light one.
    let candidates = ["/System/Library/Fonts/SFNS.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf", "C:\\Windows\\Fonts\\segoeui.ttf", "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"];
    let bundled = || crate::platform::WEB.then(|| mendy_document::text::DEFAULT_DATA.to_vec());
    let mut fonts = egui::FontDefinitions::default();
    // Sheets are shown in the font they are printed in.
    fonts.font_data.insert("sheet".into(), std::sync::Arc::new(egui::FontData::from_static(mendy_document::text::DEFAULT_DATA)));
    fonts.families.insert(egui::FontFamily::Name("sheet".into()), ["sheet", "jp", "sc", "kr"].map(String::from).to_vec());
    mendy_document::text::set_other_fonts(crate::lang::CJK.to_vec());
    if let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()).or_else(bundled) {
        fonts.font_data.insert("ui".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "ui".into());
    }
    crate::lang::fonts(&mut fonts);
    ctx.set_fonts(fonts);
}

pub fn setup_style(mut contexts: EguiContexts) -> Result {
    let ctx = contexts.ctx_mut()?;
    set_fonts(ctx);
    let mut v = egui::Visuals::light();
    v.panel_fill = PANEL_BG;
    v.window_fill = Color32::from_rgb(248, 248, 249);
    v.selection.bg_fill = Color32::from_rgb(153, 201, 239);
    v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(20, 20, 20));
    v.widgets.inactive.bg_fill = Color32::WHITE;
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(250, 250, 252);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(150, 154, 162));
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(229, 241, 251);
    v.window_corner_radius = egui::CornerRadius::same(3);
    let ink = Stroke::new(1.0, Color32::from_rgb(30, 32, 36));
    v.widgets.noninteractive.fg_stroke = ink;
    v.widgets.inactive.fg_stroke = ink;
    ctx.set_visuals(v);
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = vec2(6.0, 4.0);
    style.spacing.button_padding = vec2(6.0, 3.0);
    style.text_styles.insert(egui::TextStyle::Body, FontId::proportional(12.5));
    style.text_styles.insert(egui::TextStyle::Button, FontId::proportional(12.5));
    ctx.set_global_style(style);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn ui_system(
    mut contexts: EguiContexts,
    mut cad: ResMut<Cad>,
    mut layout: ResMut<UiLayout>,
    vi: Res<ViewInfo>,
    mut labels: ResMut<DimLabels>,
    viz: Res<SnapViz>,
    kernel: NonSend<KernelRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut exit: MessageWriter<AppExit>,
    mut window: WindowControl,
    mut touch: ResMut<crate::touch::TouchNav>,
    splash: Res<crate::splash::Splash>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    // Minimized (on Windows a small bar is left of it): nothing to lay out.
    if ctx.viewport_rect().width() < 200.0 || ctx.viewport_rect().height() < 60.0 {
        return Ok(());
    }
    if crate::lang::follow() {
        set_fonts(&ctx);
    }
    let mut root = egui::Ui::new(ctx.clone(), "root".into(), egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()));

    let mut quit = false;
    let mut bar = window.begin();
    crate::splash::draw(&ctx, &splash, cad.loading.as_ref());
    if splash.covers() {
        layout.viewport = to_rect(if crate::splash::CARD { crate::splash::hidden_view(&ctx) } else { root.available_rect_before_wrap() });
        layout.pointer_over_ui = true;
        layout.mid_drag_started_in_vp = false;
        layout.keyboard_free = false;
        if let Some(g) = &mut touch.gesture {
            g.over_ui = Some(true);
        }
        labels.0.clear();
        // The card has no border and cannot be resized.
        if !crate::splash::CARD {
            titlebar::edges(&ctx, &mut bar);
        }
        window.finish(bar);
        return Ok(());
    }
    if cad.quit {
        exit.write(AppExit::Success);
    }
    crate::platform::recover_window(&ctx, &mut cad);
    crate::shortcuts::toolbar(&ctx);
    let touch_bar = !cad.home;
    crate::tablet::frame(&ctx, &mut cad, layout.viewport, touch.lens, touch_bar);
    if cad.home {
        crate::home::menu_bar(&mut root, &mut cad, &mut bar, &mut quit);
        status_bar(&mut root, &mut cad);
        #[cfg(not(target_arch = "wasm32"))]
        crate::ai::panel(&mut root, &mut cad);
        layout.viewport = to_rect(root.available_rect_before_wrap());
        crate::home::page(&mut root, &mut cad);
        popups(&ctx, &mut cad, &vi);
        layout.pointer_over_ui = true;
        layout.mid_drag_started_in_vp = false;
        layout.keyboard_free = !ctx.egui_wants_keyboard_input();
        if let Some(g) = &mut touch.gesture {
            g.over_ui = Some(true);
        }
        labels.0.clear();
        titlebar::edges(&ctx, &mut bar);
        quit |= window.finish(bar);
        if quit {
            exit.write(AppExit::Success);
        }
        return Ok(());
    }
    if cad.in_drawing && cad.drawing.is_some() {
        crate::drawing::drawing_ui(&mut root, &mut cad, &kernel, &mut bar, &mut quit);
        popups(&ctx, &mut cad, &vi);
        // The part behind the sheet gets no mouse and no keys.
        layout.pointer_over_ui = true;
        layout.mid_drag_started_in_vp = false;
        layout.keyboard_free = false;
        if let Some(g) = &mut touch.gesture {
            g.over_ui = Some(true);
        }
        labels.0.clear();
        titlebar::edges(&ctx, &mut bar);
        quit |= window.finish(bar);
        if quit && commands::confirm_discard(&mut cad, crate::prompt::Next::Quit) {
            exit.write(AppExit::Success);
        }
        return Ok(());
    }
    let assembly = cad.in_assembly();
    let recording = cad.asm.as_ref().is_some_and(|a| a.locked());
    let compact = !assembly && ctx.viewport_rect().width() < crate::compact::WIDTH;
    if assembly {
        crate::assembly::bars(&mut root, &mut cad, &kernel, &mut bar, &mut quit);
        status_bar(&mut root, &mut cad);
        crate::drawing::document_tabs(&mut root, &mut cad);
        if cad.in_assembly() {
            crate::assembly::tabs(&mut root, &mut cad);
            crate::assembly::motion_panel(&mut root, &mut cad);
        }
    } else if compact {
        crate::compact::bar(&mut root, &mut cad, &kernel);
    } else {
        menu_bar(&mut root, &mut cad, &kernel, &mut bar, &mut quit);
        command_manager(&mut root, &mut cad);
        if std::mem::take(&mut cad.export_flat) {
            commands::export_flat(&mut cad, &kernel);
        }
        status_bar(&mut root, &mut cad);
        crate::drawing::document_tabs(&mut root, &mut cad);
        // (A sketch of an assembly: the view stays where it was.)
        if crate::assembly::layout::active(&cad) {
            crate::assembly::tabs(&mut root, &mut cad);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if !compact {
        crate::ai::panel(&mut root, &mut cad);
    }
    if !compact {
        crate::plugins::library::pane(&mut root, &mut cad);
        crate::plugins::panels::dock(&mut root, &mut cad);
    }
    if assembly {
        // The menus may have closed it.
        if cad.in_assembly() {
            crate::assembly::panel(&mut root, &mut cad);
        }
    } else if compact {
        if cad.compact_tree || pm_wanted(&cad) {
            left_panel(&mut root, &mut cad);
        }
    } else {
        let wanted = cad.pm.is_some() || cad.sim.edit.is_some() || cad.cam.edit.is_some() || cad.look_edit.is_some() || cad.sketch.as_ref().is_some_and(|s| s.tool.waits());
        if crate::side::shown(&mut cad, wanted) {
            left_panel(&mut root, &mut cad);
        }
    }

    let vp = root.available_rect_before_wrap();
    layout.viewport = to_rect(vp);

    // ---- viewport overlays ----
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("vp_overlay"))).with_clip_rect(vp);
    labels.0.clear();
    if !recording {
        crate::sim::frame(&ctx, &mut cad);
        crate::sim::overlay(&ctx, vp, &mut cad, &vi);
        crate::cam::frame(&ctx, &mut cad);
        crate::cam::overlay(&ctx, vp, &mut cad, &vi);
    }
    draw_overlays(&ctx, &painter, vp, &mut cad, &vi, &viz, &mut labels);
    if !recording {
        crate::dim_tags::draw(&ctx, &painter, vp, &mut cad, &vi);
    }
    if vp.width() > 250.0 && !recording {
        heads_up_toolbar(&ctx, vp, &mut cad);
    }
    confirmation_corner(&ctx, vp, &mut cad);
    if !recording {
        isolate_corner(&ctx, vp, &mut cad);
    }
    if !compact && !recording {
        crate::side::handle(&ctx, vp, &mut cad);
    }
    if assembly && cad.in_assembly() && !recording {
        crate::assembly::overlays(&ctx, vp, &mut cad);
    }
    if !compact && !assembly {
        flyout_tree(&ctx, vp, &mut cad);
    }
    // Which way the eye is: what turns clockwise depends on it.
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("eye"), vi.rot * bevy::math::Vec3::Z));
    // The view cube has the triad's axes, in the same corner.
    if crate::prefs::get().triad && !crate::prefs::get().view_cube && !recording {
        triad(&painter, vp, &vi, false);
    }
    if !recording {
        crate::view_aids::view_cube(&ctx, vp, &vi, &mut cad);
    }
    #[cfg(not(target_arch = "wasm32"))]
    crate::ai::attach::pins(&painter, &cad, &vi);
    popups(&ctx, &mut cad, &vi);
    // Mass properties and sections read the kernel, which is on another
    // thread while the model is built or previewed: they come back after.
    if !recording && !cad.lent {
        crate::evaluate::windows(&ctx, &mut cad, &kernel.0);
        if !cad.in_assembly() {
            crate::select::trace(&mut cad, &kernel.0);
            crate::select::light_features(&mut cad, &kernel.0);
            crate::looks_ui::find_owners(&mut cad, &kernel.0);
        }
        crate::sketch3d::intersect_pending(&mut cad, &kernel.0);
        if cad.intersect_now {
            crate::picture_ui::intersection_curve(&mut cad, &kernel.0);
        }
    }
    crate::extra_ui::dialogs(&ctx, &mut cad);
    crate::bodies::window(&ctx, &mut cad);
    crate::repair_ui::window(&ctx, &mut cad);
    modify_box(&ctx, &mut cad, &vi);
    numeric_box(&ctx, &mut cad, &vi);
    crate::equations_ui::equations_window(&ctx, &mut cad);
    crate::config_ui::windows(&ctx, &mut cad);
    crate::weld_ui::window(&ctx, &mut cad);
    crate::weld_profiles::window(&ctx, &mut cad);
    if !cad.in_drawing && !cad.home {
        crate::select::window(&ctx, &mut cad, vi.viewport);
        crate::picture_ui::window(&ctx, &mut cad);
    }
    crate::assembly::pack::windows(&ctx, &mut cad);
    context_menu(&ctx, &mut cad, &vi);
    commands::export_asked(&mut cad, &kernel);
    crate::select::select_other(&ctx, &mut cad);
    crate::sketch3d::modify_window(&ctx, &mut cad);

    titlebar::edges(&ctx, &mut bar);
    quit |= window.finish(bar);

    if let Some(g) = touch.gesture.as_mut().filter(|g| g.over_ui.is_none()) {
        let p = to_pos(g.start);
        g.over_ui = Some(!vp.contains(p) || ctx.layer_id_at(p).is_some_and(|l| l.order != egui::Order::Background));
    }

    // ---- input routing ----
    let pos = ctx.pointer_latest_pos();
    let over_layer = pos.and_then(|p| ctx.layer_id_at(p)).is_some_and(is_ui_layer);
    layout.pointer_over_ui = cad.prompt.is_some() || cad.notice.is_some() || cad.donate || pos.is_none_or(|p| !vp.contains(p)) || over_layer || ctx.egui_is_using_pointer() && !buttons.pressed(MouseButton::Middle);
    layout.over_selector = !recording && !cad.in_drawing && !cad.home && crate::view_selector::show(&ctx, &painter, vp, &vi, &mut cad, !layout.pointer_over_ui);
    if !layout.pointer_over_ui && !layout.over_selector && !recording && touch.gesture.is_none() {
        crate::cursor::badge(&ctx, &cad, vp);
        crate::cursor::readout(&ctx, &mut cad, &vi, vp);
    }
    // A tree row pointed at before: the pointer is now elsewhere off the
    // view, and the sketch it lit goes dark again.
    let tree_hover = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("tree_hover"))).unwrap_or(false);
    if layout.pointer_over_ui && !tree_hover && matches!(cad.hover, Some(Sel::Feature(_))) {
        cad.hover = None;
    }
    layout.keyboard_free = !ctx.egui_wants_keyboard_input() && cad.prompt.is_none() && cad.keys.is_none() && !cad.donate;
    if buttons.just_pressed(MouseButton::Middle) {
        layout.mid_drag_started_in_vp = !layout.pointer_over_ui;
    }
    if !buttons.pressed(MouseButton::Middle) {
        layout.mid_drag_started_in_vp = false;
    }
    if quit && commands::confirm_discard(&mut cad, crate::prompt::Next::Quit) {
        exit.write(AppExit::Success);
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Menu bar + quick access
// ---------------------------------------------------------------------

fn menu_bar(ui: &mut egui::Ui, cad: &mut Cad, kernel: &KernelRes, bar: &mut TitleBar, quit: &mut bool) {
    egui::Panel::top("menubar").frame(egui::Frame::new().fill(Color32::from_rgb(232, 234, 238)).inner_margin(egui::Margin::symmetric(6, 2))).show(ui, |ui| {
        ui.horizontal(|ui| {
            // Brand
            crate::home::brand(ui, bar);
            ui.separator();
            // MenuBar would claim the whole row; plain menu buttons leave room
            // for the quick access toolbar.
            ui.scope(|ui| {
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                ui.menu_button("File", |ui| {
                    if crate::icons::menu_item(ui, "New Part...           Ctrl+N").clicked() {
                        commands::new_doc(cad);
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "New Assembly...").clicked() {
                        crate::assembly::new_assembly(cad);
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Open...               Ctrl+O").clicked() {
                        commands::open_doc(cad);
                        ui.close();
                    }
                    crate::home::recent_menu(ui, &mut cad.open_next);
                    if crate::icons::menu_item(ui, "Close                  Ctrl+W").clicked() {
                        commands::close_doc(cad);
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Save                    Ctrl+S").clicked() {
                        commands::save_doc(cad, false);
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Save As...").clicked() {
                        commands::save_doc(cad, true);
                        ui.close();
                    }
                    if crate::platform::WEB && crate::icons::menu_item(ui, "Download a Copy").clicked() {
                        crate::platform::download_copy(cad);
                        ui.close();
                    }
                    if crate::icons::menu_item_on(ui, !cad.in_assembly(), "Properties...").clicked() {
                        cad.cfg.props = true;
                        ui.close();
                    }
                    ui.separator();
                    if crate::icons::menu_item(ui, "Make Drawing from Part").clicked() {
                        crate::drawing::make(cad);
                        ui.close();
                    }
                    if crate::icons::menu_item_on(ui, cad.asm.is_none(), "Make Assembly from Part").clicked() {
                        crate::assembly::make_from_part(cad);
                        ui.close();
                    }
                    ui.separator();
                    export_menu(ui, cad, kernel);
                    if !crate::platform::WEB && crate::icons::menu_item(ui, "Exit").clicked() {
                        *quit = true;
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if crate::icons::menu_item_on(ui, !cad.undo.is_empty(), "Undo   Ctrl+Z").clicked() {
                        cad.undo();
                        ui.close();
                    }
                    if crate::icons::menu_item_on(ui, !cad.redo.is_empty(), "Redo   Ctrl+Y").clicked() {
                        cad.redo();
                        ui.close();
                    }
                    ui.separator();
                    if !crate::sketch3d::active(cad) && cad.pm.is_none() {
                        if crate::icons::menu_item_on(ui, !cad.selection.is_empty(), "Copy   Ctrl+C").clicked() {
                            if cad.sketch.is_some() { commands::copy_entities(cad) } else { commands::copy_features(cad) }
                            ui.close();
                        }
                        if crate::icons::menu_item_on(ui, !cad.clip_features.is_empty(), "Paste   Ctrl+V").clicked() {
                            commands::paste_features(cad);
                            ui.close();
                        }
                        if cad.sketch.is_some() && crate::icons::menu_item(ui, "Select All   Ctrl+A").clicked() {
                            commands::select_entities(cad);
                            ui.close();
                        }
                        ui.separator();
                    }
                    if crate::icons::menu_item(ui, "Rebuild   Ctrl+B").clicked() {
                        cad.needs_rebuild = true;
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Delete    Del").clicked() {
                        if cad.sketch.is_some() {
                            sketch_mode::delete_selection(cad);
                        } else {
                            delete_selected_features(cad);
                        }
                        ui.close();
                    }
                    ui.separator();
                    // (For what is selected, or else the whole part.)
                    if crate::icons::menu_row(ui, Some(Icon::Appearance), true, "Appearance...").clicked() {
                        let level = crate::looks_ui::selected_level(cad);
                        crate::looks_ui::start_look(cad, level);
                        ui.close();
                    }
                });
                ui.menu_button("View", |ui| {
                    display_menu(ui, cad);
                    crate::icons::submenu(ui, Icon::Eye, "Hide/Show", |ui| hide_show(ui, cad, ""));
                    crate::side::menu_row(ui, cad);
                    ui.separator();
                    for v in [StdView::Front, StdView::Back, StdView::Left, StdView::Right, StdView::Top, StdView::Bottom, StdView::Isometric, StdView::Trimetric] {
                        if crate::icons::menu_row(ui, Some(v.icon()), true, v.label()).clicked() {
                            cad.view_requests.push(ViewRequest::Std(v));
                            ui.close();
                        }
                    }
                    if crate::icons::menu_item(ui, "Zoom to Fit    F").clicked() {
                        cad.view_requests.push(ViewRequest::Fit);
                        ui.close();
                    }
                });
                ui.menu_button("Insert", |ui| {
                    ui.menu_button("       Boss/Base", |ui| {
                        cmd_item(ui, cad, "Extrude...", CadCmd::ExtrudeBoss);
                        cmd_item(ui, cad, "Revolve...", CadCmd::RevolveBoss);
                        cmd_item(ui, cad, "Sweep...", CadCmd::SweepBoss);
                        cmd_item(ui, cad, "Loft...", CadCmd::LoftBoss);
                        cmd_item(ui, cad, "Boundary...", CadCmd::Extra(mendy_document::extra::ExtraKind::BoundaryBoss));
                    });
                    ui.menu_button("       Cut", |ui| {
                        cmd_item(ui, cad, "Extrude...", CadCmd::ExtrudeCut);
                        cmd_item(ui, cad, "Revolve...", CadCmd::RevolveCut);
                        cmd_item(ui, cad, "Sweep...", CadCmd::SweepCut);
                        cmd_item(ui, cad, "Loft...", CadCmd::LoftCut);
                        cmd_item(ui, cad, "Boundary...", CadCmd::Extra(mendy_document::extra::ExtraKind::BoundaryCut));
                    });
                    ui.menu_button("       Features", |ui| {
                        cmd_item(ui, cad, "Fillet...", CadCmd::Fillet);
                        cmd_item(ui, cad, "Chamfer...", CadCmd::Chamfer);
                        cmd_item(ui, cad, "Shell...", CadCmd::Shell);
                        cmd_item(ui, cad, "Draft...", CadCmd::Extra(mendy_document::extra::ExtraKind::Draft));
                        cmd_item(ui, cad, "Split...", CadCmd::Split);
                        cmd_item(ui, cad, "Move/Copy Body...", CadCmd::CopyBody);
                        cmd_item(ui, cad, "Hole Wizard...", CadCmd::HoleWizard);
                        cmd_item(ui, cad, "Rib...", CadCmd::Extra(mendy_document::extra::ExtraKind::Rib));
                        cmd_item(ui, cad, "Thread...", CadCmd::Extra(mendy_document::extra::ExtraKind::Thread));
                        cmd_item(ui, cad, "Wrap...", CadCmd::Extra(mendy_document::extra::ExtraKind::Wrap));
                        cmd_item(ui, cad, "Indent...", CadCmd::Extra(mendy_document::extra::ExtraKind::Indent));
                        cmd_item(ui, cad, "Dome...", CadCmd::Extra(mendy_document::extra::ExtraKind::Dome));
                        cmd_item(ui, cad, "Tab and Slot...", CadCmd::Extra(mendy_document::extra::ExtraKind::TabSlot));
                        cmd_item(ui, cad, "Flex...", CadCmd::Extra(mendy_document::extra::ExtraKind::Flex));
                        cmd_item(ui, cad, "Deform...", CadCmd::Extra(mendy_document::extra::ExtraKind::Deform));
                        cmd_item(ui, cad, "Freeform...", CadCmd::Extra(mendy_document::extra::ExtraKind::Surf(mendy_document::extra::SurfOp::Freeform)));
                        cmd_item(ui, cad, "Scale...", CadCmd::Extra(mendy_document::extra::ExtraKind::Scale));
                        cmd_item(ui, cad, "Combine...", CadCmd::Extra(mendy_document::extra::ExtraKind::Combine));
                        cmd_item(ui, cad, "Cavity...", CadCmd::Extra(mendy_document::extra::ExtraKind::Cavity));
                        cmd_item(ui, cad, "Intersect...", CadCmd::Extra(mendy_document::extra::ExtraKind::Intersect));
                        if crate::icons::menu_item(ui, "Save Bodies...").clicked() {
                            crate::bodies::start(cad, None);
                            ui.close();
                        }
                        cmd_item(ui, cad, "Delete/Keep Body...", CadCmd::Extra(mendy_document::extra::ExtraKind::DeleteBody));
                    });
                    ui.menu_button("       Fastening Feature", |ui| {
                        cmd_item(ui, cad, "Mounting Boss...", CadCmd::Extra(mendy_document::extra::ExtraKind::MountingBoss));
                        cmd_item(ui, cad, "Snap Hook...", CadCmd::Extra(mendy_document::extra::ExtraKind::SnapHook));
                        cmd_item(ui, cad, "Vent...", CadCmd::Extra(mendy_document::extra::ExtraKind::Vent));
                        cmd_item(ui, cad, "Lip/Groove...", CadCmd::Extra(mendy_document::extra::ExtraKind::LipGroove));
                    });
                    ui.menu_button("       Pattern/Mirror", |ui| {
                        cmd_item(ui, cad, "Mirror...", CadCmd::Mirror);
                        cmd_item(ui, cad, "Linear Pattern...", CadCmd::LinearPattern);
                        cmd_item(ui, cad, "Circular Pattern...", CadCmd::CircularPattern);
                        cmd_item(ui, cad, "Curve Driven Pattern...", CadCmd::Extra(mendy_document::extra::ExtraKind::CurvePattern));
                        cmd_item(ui, cad, "Sketch Driven Pattern...", CadCmd::Extra(mendy_document::extra::ExtraKind::SketchPattern));
                        cmd_item(ui, cad, "Table Driven Pattern...", CadCmd::Extra(mendy_document::extra::ExtraKind::TablePattern));
                        cmd_item(ui, cad, "Variable Pattern...", CadCmd::Extra(mendy_document::extra::ExtraKind::VariablePattern));
                        cmd_item(ui, cad, "Fill Pattern...", CadCmd::Extra(mendy_document::extra::ExtraKind::FillPattern));
                    });
                    ui.menu_button("       Sheet Metal", |ui| {
                        use mendy_document::extra::ExtraKind as X;
                        for k in [X::SheetBase, X::LoftedBend, X::ConvertSheet, X::EdgeFlange, X::MiterFlange, X::Hem, X::SweptFlange, X::SketchedBend, X::Jog, X::ClosedCorner, X::Unfold, X::Fold, X::Form, X::SheetGusset] {
                            cmd_item(ui, cad, &format!("{}...", k.label()), CadCmd::Extra(k));
                        }
                        if crate::icons::menu_item(ui, "Flatten").clicked() {
                            commands::toggle_flat(cad);
                            ui.close();
                        }
                    });
                    ui.menu_button("       Surface", |ui| {
                        for op in mendy_document::extra::SurfOp::ALL.into_iter().filter(|o| !matches!(o, mendy_document::extra::SurfOp::ReplaceFace | mendy_document::extra::SurfOp::CutWith | mendy_document::extra::SurfOp::ThickenCut)) {
                            cmd_item(ui, cad, &format!("{}...", op.label().trim_start_matches("Surface-")), CadCmd::Extra(mendy_document::extra::ExtraKind::Surf(op)));
                        }
                        ui.separator();
                        cmd_item(ui, cad, "Thicken...", CadCmd::Extra(mendy_document::extra::ExtraKind::Thicken));
                        cmd_item(ui, cad, "Extrude...", CadCmd::Extra(mendy_document::extra::ExtraKind::SurfaceExtrude));
                    });
                    ui.menu_button("       Cut", |ui| {
                        cmd_item(ui, cad, "With Surface...", CadCmd::Extra(mendy_document::extra::ExtraKind::Surf(mendy_document::extra::SurfOp::CutWith)));
                        cmd_item(ui, cad, "Thicken...", CadCmd::Extra(mendy_document::extra::ExtraKind::Surf(mendy_document::extra::SurfOp::ThickenCut)));
                    });
                    ui.menu_button("       Face", |ui| {
                        cmd_item(ui, cad, "Replace...", CadCmd::Extra(mendy_document::extra::ExtraKind::Surf(mendy_document::extra::SurfOp::ReplaceFace)));
                        cmd_item(ui, cad, "Delete...", CadCmd::Extra(mendy_document::extra::ExtraKind::DeleteFace));
                        cmd_item(ui, cad, "Move...", CadCmd::Extra(mendy_document::extra::ExtraKind::MoveFace));
                    });
                    ui.menu_button("       Curve", |ui| {
                        cmd_item(ui, cad, "Helix/Spiral...", CadCmd::Helix);
                        cmd_item(ui, cad, "Tapered Helix / Spiral...", CadCmd::Extra(mendy_document::extra::ExtraKind::TaperHelix));
                        cmd_item(ui, cad, "Curve Through XYZ Points...", CadCmd::Extra(mendy_document::extra::ExtraKind::Curve));
                        cmd_item(ui, cad, "Curve Through Reference Points...", CadCmd::Extra(mendy_document::extra::ExtraKind::CurveRefs));
                        cmd_item(ui, cad, "Composite...", CadCmd::Extra(mendy_document::extra::ExtraKind::Composite));
                        cmd_item(ui, cad, "Split Line...", CadCmd::Extra(mendy_document::extra::ExtraKind::SplitLine));
                        cmd_item(ui, cad, "Projected...", CadCmd::Extra(mendy_document::extra::ExtraKind::ProjectedCurve));
                    });
                    ui.menu_button("       Reference Geometry", |ui| {
                        cmd_item(ui, cad, "Plane...", CadCmd::RefPlane);
                        cmd_item(ui, cad, "Axis...", CadCmd::Extra(mendy_document::extra::ExtraKind::Axis));
                        cmd_item(ui, cad, "Coordinate System...", CadCmd::Extra(mendy_document::extra::ExtraKind::CoordSys));
                        cmd_item(ui, cad, "Point...", CadCmd::Extra(mendy_document::extra::ExtraKind::RefPoint));
                        cmd_item(ui, cad, "Connection Point...", CadCmd::Extra(mendy_document::extra::ExtraKind::ConnectPoint));
                    });
                    ui.separator();
                    cmd_item(ui, cad, "Part...", CadCmd::Extra(mendy_document::extra::ExtraKind::InsertPart));
                    cmd_item(ui, cad, "Mirror Part...", CadCmd::Extra(mendy_document::extra::ExtraKind::MirrorPart));
                    ui.separator();
                    if crate::icons::menu_item(ui, "Sketch").clicked() {
                        sketch_button(cad);
                        ui.close();
                    }
                    cmd_item(ui, cad, "3D Sketch", CadCmd::Extra(mendy_document::extra::ExtraKind::Sketch3d));
                });
                ui.menu_button("Tools", |ui| {
                    if crate::icons::menu_toggle(ui, cad.filter.visible(), Icon::Filter, "Selection Filter   F5").on_hover_text("Lets only faces, edges or vertices be selected.").clicked() {
                        cad.filter.toggle();
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Hardware...").on_hover_text("Standard screws, nuts, washers, pins and bearings (ISO).").clicked() {
                        crate::hardware::open(cad, false);
                        ui.close();
                    }
                    if crate::icons::menu_item_on(ui, !cad.in_assembly(), "Convert Mesh...").on_hover_text("An imported STL, OBJ or 3MF body made of planes, cylinders, cones, spheres and tori instead of triangles.").clicked() {
                        crate::import_ui::start_convert(cad);
                        ui.close();
                    }
                    if !crate::platform::WEB {
                        ui.menu_button("       Post Process", |ui| {
                            let bodies = selected_solids(cad);
                            if print_items(ui, cad, &bodies) {
                                ui.close();
                            }
                            crate::plugins::menu_items(ui, true);
                        });
                    }
                    if crate::plugins::has_items(false) {
                        ui.menu_button("       Plugins", |ui| {
                            crate::plugins::menu_items(ui, false);
                        });
                    }
                    ui.menu_button("       Sketch Entities", |ui| {
                        for t in [SketchTool::Line, SketchTool::Centerline, SketchTool::CornerRect, SketchTool::CenterRect, SketchTool::Circle, SketchTool::Arc, SketchTool::TangentArc, SketchTool::Point, SketchTool::Slot, SketchTool::Spline, SketchTool::Text] {
                            if crate::icons::menu_item_on(ui, cad.sketch.is_some(), t.label()).clicked() {
                                set_tool(cad, t);
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("       Sketch Tools", |ui| {
                        for t in [SketchTool::Fillet, SketchTool::Offset, SketchTool::Convert] {
                            if crate::icons::menu_item_on(ui, cad.sketch.is_some(), t.label()).clicked() {
                                set_tool(cad, t);
                                ui.close();
                            }
                        }
                        if crate::icons::menu_item_on(ui, cad.sketch.is_some(), "Repair Sketch...").clicked() {
                            crate::repair_ui::toggle(cad);
                            ui.close();
                        }
                        if crate::icons::menu_item_on(ui, cad.sketch.is_some(), "Mirror Entities").clicked() {
                            sketch_mode::mirror_selected(cad);
                            ui.close();
                        }
                        if crate::icons::menu_item_on(ui, cad.sketch.is_some(), "Sketch Picture...").on_hover_text("A picture on the sketch plane, to trace over.").clicked() {
                            crate::picture_ui::start_picture(cad);
                            ui.close();
                        }
                        let pictures = cad.active_sketch().is_some_and(|s| !s.pictures.is_empty());
                        if pictures && crate::icons::menu_item(ui, "Edit Sketch Picture...").clicked() {
                            cad.picture_edit = Some(0);
                            ui.close();
                        }
                        if crate::icons::menu_item_on(ui, cad.sketch.is_some(), "Insert DXF...").on_hover_text("Adds the lines and curves of a DXF file to the open sketch.").clicked() {
                            crate::picture_ui::start_dxf(cad);
                            ui.close();
                        }
                        if crate::icons::menu_item_on(ui, cad.sketch.is_some(), "Intersection Curve").on_hover_text("Sketch lines where the sketch plane cuts the model.").clicked() {
                            cad.intersect_now = true;
                            ui.close();
                        }
                        if crate::icons::menu_item(ui, "Save Sketch as DXF...").on_hover_text("The open or selected sketch, as a DXF file.").clicked() {
                            crate::picture_ui::save_sketch_dxf(cad);
                            ui.close();
                        }
                    });
                    if crate::icons::menu_item_on(ui, cad.sketch.is_some(), "Trim Entities").clicked() {
                        set_tool(cad, SketchTool::Trim);
                        ui.close();
                    }
                    if crate::icons::menu_item_on(ui, cad.sketch.is_some(), "Smart Dimension").clicked() {
                        set_tool(cad, SketchTool::SmartDim);
                        ui.close();
                    }
                    ui.separator();
                    if crate::icons::menu_item(ui, "Equations...").clicked() {
                        cad.equations_open = true;
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Mass Properties...").clicked() {
                        cad.mass_props = true;
                        ui.close();
                    }
                    if !crate::platform::WEB && crate::icons::menu_item(ui, "AI Assistant").clicked() {
                        cad.ai_open = true;
                        cad.ai_focus = true;
                        ui.close();
                    }
                    if !crate::platform::WEB && crate::icons::menu_item(ui, "AI Assistant Settings...").clicked() {
                        cad.ai_settings = true;
                        ui.close();
                    }
                    if !crate::platform::WEB && crate::icons::menu_item(ui, "AI Access (MCP)...").clicked() {
                        cad.mcp_open = true;
                        ui.close();
                    }
                    crate::profiles::menu(ui, cad);
                    crate::lang::menu(ui);
                    if crate::icons::menu_item(ui, "Customize...").clicked() {
                        crate::shortcuts::open(cad);
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Options...").clicked() {
                        crate::prefs_ui::open(cad, crate::prefs_ui::Page::General);
                        ui.close();
                    }
                });
                ui.menu_button("Help", |ui| {
                    if crate::icons::menu_item(ui, "Keyboard Shortcuts...").clicked() {
                        cad.shortcuts = true;
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "About Mendy CAD...").clicked() {
                        cad.about = true;
                        ui.close();
                    }
                    if !crate::platform::WEB && crate::icons::menu_item(ui, "AI Skills...").clicked() {
                        cad.mcp_open = true;
                        ui.close();
                    }
                });
            });
            ui.separator();
            // Quick access toolbar
            let q = |ui: &mut egui::Ui, i: Icon, tip: &str| icon_button(ui, i, 18.0, None, false, true, tip).clicked();
            if q(ui, Icon::New, "New (Ctrl+N)") {
                commands::new_doc(cad);
            }
            if q(ui, Icon::Open, "Open (Ctrl+O)") {
                commands::open_doc(cad);
            }
            if q(ui, Icon::Save, "Save (Ctrl+S)") {
                commands::save_doc(cad, false);
            }
            let (back, forth) = (!cad.undo.is_empty(), !cad.redo.is_empty());
            if icon_button(ui, Icon::Undo, 18.0, None, false, back, "Undo (Ctrl+Z)").clicked() {
                cad.undo();
            }
            if icon_button(ui, Icon::Redo, 18.0, None, false, forth, "Redo (Ctrl+Y)").clicked() {
                cad.redo();
            }
            if q(ui, Icon::Rebuild, "Rebuild (Ctrl+B)") {
                cad.needs_rebuild = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            crate::ai::toggle(ui, cad);
            let title = format!("{}{}", cad.doc.name, if cad.dirty_file { " *" } else { "" });
            titlebar::controls(ui, bar, cad, &title);
        });
    });
}

fn cmd_item(ui: &mut egui::Ui, cad: &mut Cad, label: &str, c: CadCmd) {
    let icon = match c {
        CadCmd::Extra(k) => Some(extra_icon(k)),
        _ => crate::icons::menu_icon(label),
    };
    if crate::icons::menu_row(ui, icon, true, label).clicked() {
        commands::start_command(cad, c);
        ui.close();
    }
}

/// Delete, with nothing open: the features selected; or bodies selected go to
/// Delete/Keep Body, which leaves the features that made them.
pub fn delete_selected_features(cad: &mut Cad) {
    let feats: Vec<FeatureId> = cad.selection.iter().filter_map(|s| if let Sel::Feature(f) = s { Some(*f) } else { None }).collect();
    let bodies: Vec<usize> = cad.selection.iter().filter_map(|s| if let Sel::Body(b) = s { Some(*b) } else { None }).collect();
    if feats.is_empty() && !bodies.is_empty() {
        delete_bodies(cad, &bodies);
    } else {
        commands::ask_delete(cad, feats);
    }
}

/// Delete/Keep Body, with these in it.
fn delete_bodies(cad: &mut Cad, bodies: &[usize]) {
    cad.selection = bodies.iter().map(|b| Sel::Body(*b)).collect();
    commands::start_command(cad, CadCmd::Extra(mendy_document::extra::ExtraKind::DeleteBody));
}

pub fn set_tool(cad: &mut Cad, t: SketchTool) {
    let picked = cad.selection.clone();
    if let Some(s) = &mut cad.sketch {
        s.tool = if s.tool == t && t != SketchTool::Select { SketchTool::Select } else { t };
        s.ts = ToolState::default();
        s.modify = None;
        cad.selection.clear();
    }
    sketch_mode::take_selection(cad, &picked);
}

/// The Sketch button: edit / exit the active sketch, start one on the
/// selected plane/face, or wait for a plane pick.
pub fn sketch_button(cad: &mut Cad) {
    if cad.sketch.is_some() {
        commands::exit_sketch(cad, true);
        return;
    }
    if cad.pm.is_some() || cad.ai.sketch.is_some() {
        return;
    }
    if cad.in_assembly() {
        crate::assembly::layout::sketch(cad);
        return;
    }
    let sel_sketch = cad.selection.iter().find_map(|s| if let Sel::Feature(id) = s { cad.doc.get(*id).filter(|f| matches!(f.kind, FeatureKind::Sketch { .. })).map(|f| f.id) } else { None });
    if let Some(id) = sel_sketch {
        commands::edit_sketch(cad, id);
        return;
    }
    if let Some((_, c, n)) = cad.ghost_face {
        commands::sketch_on_other(cad, c, n, AfterSketch::None);
        return;
    }
    let plane = cad.selection.iter().find_map(|s| commands::sel_to_plane(cad, s));
    match plane {
        Some(p) => commands::start_sketch(cad, p, AfterSketch::None),
        None => {
            cad.awaiting_sketch_plane = true;
            cad.selection.clear();
            cad.set_status("Select a plane on which to create a sketch for the entity.");
        }
    }
}

// ---------------------------------------------------------------------
// CommandManager
// ---------------------------------------------------------------------

fn command_manager(ui: &mut egui::Ui, cad: &mut Cad) {
    egui::Panel::top("cmdmgr").frame(egui::Frame::new().fill(PANEL_BG).inner_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 0 }).stroke(Stroke::new(1.0, Color32::from_rgb(205, 208, 214)))).show(ui, |ui| {
        // Too wide for a tablet: it can be dragged sideways.
        let scroll = egui::ScrollArea::horizontal().id_salt("cm_scroll").auto_shrink([false, true]);
        scroll.show(ui, |ui| ui.horizontal(|ui| {
            ui.set_min_height(68.0);
            // A sketch of an assembly: there is nothing else to do on it.
            let layout = crate::assembly::layout::active(cad);
            let shown = if layout { CmTab::Sketch } else { cad.cm_tab };
            crate::search::set_tab(Some(shown as u8));
            match cad.plugin_tab.clone().filter(|t| !layout && crate::plugins::own_tabs(cad).contains(t)) {
                Some(t) => crate::plugins::ribbon(ui, cad, &t, 30.0),
                None => ribbon_tab(ui, cad, shown),
            }
            // The other tabs, unseen: their commands can be searched for.
            for t in CmTab::ALL {
                if t != shown && !layout {
                    crate::search::set_tab(Some(t as u8));
                    let mut hidden = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).invisible());
                    ribbon_tab(&mut hidden, cad, t);
                }
            }
            crate::search::set_tab(None);
        }));
        // Tabs (SolidWorks puts them under the buttons).
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let layout = crate::assembly::layout::active(cad);
            let plugins = crate::plugins::has_ribbon();
            let own = if layout { vec![] } else { crate::plugins::own_tabs(cad) };
            let mine = cad.plugin_tab.clone().filter(|t| own.contains(t));
            let all = CmTab::ALL.into_iter().filter(|t| if layout { *t == CmTab::Sketch } else { *t != CmTab::Plugins || plugins }).map(|t| (Some(t), t.name().to_string()));
            for (t, name) in all.chain(own.iter().map(|n| (None, n.clone()))) {
                let sel = if t.is_some() { layout || mine.is_none() && t == Some(cad.cm_tab) } else { mine.as_ref() == Some(&name) };
                let txt = egui::RichText::new(&name).size(12.5).color(if sel { ACCENT } else { Color32::from_rgb(60, 60, 60) });
                let resp = ui.add(egui::Button::new(txt).fill(if sel { Color32::WHITE } else { PANEL_BG }).stroke(if sel { Stroke::new(1.0, Color32::from_rgb(200, 200, 205)) } else { Stroke::NONE }).corner_radius(egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }).min_size(vec2(78.0, 22.0)));
                if sel {
                    let r = resp.rect;
                    ui.painter().line_segment([r.left_top() + vec2(1.0, 0.5), r.right_top() + vec2(-1.0, 0.5)], Stroke::new(2.0, ACCENT));
                }
                crate::search::seen(ui, "tab:", &name, resp.rect);
                if resp.clicked() {
                    match t {
                        Some(t) => (cad.cm_tab, cad.plugin_tab) = (t, None),
                        None => cad.plugin_tab = Some(name.clone()),
                    }
                }
            }
        });
    });
}

/// The buttons of one ribbon tab.
pub fn ribbon_tab(ui: &mut egui::Ui, cad: &mut Cad, tab: CmTab) {
    ribbon_tab_own(ui, cad, tab);
    // The plugins' buttons put in this tab, after its own.
    crate::plugins::ribbon(ui, cad, tab.name(), 30.0);
}

fn ribbon_tab_own(ui: &mut egui::Ui, cad: &mut Cad, tab: CmTab) {
    let in_sketch = cad.sketch.is_some();
    let big = 30.0;
    let tool = cad.sketch.as_ref().map(|s| s.tool);
    match tab {
        CmTab::Features => {
            let pm_free = cad.pm.is_none();
            let b = |ui: &mut egui::Ui, cad: &mut Cad, i: Icon, l: &str, c: CadCmd, tip: &str| {
                if icon_button(ui, i, big, Some(l), cad.pm.as_ref().is_some_and(|p| p.cmd == c), pm_free || cad.pm.as_ref().is_some_and(|p| p.cmd == c), tip).clicked() {
                    commands::start_command(cad, c);
                }
            };
            let _ = &b;
            let on = pm_free;
            type C = CadCmd;
            use mendy_document::extra::ExtraKind as X;
            flyout(ui, cad, "boss", on, big, &[(Icon::Extrude, "Extruded\nBoss/Base", Act::Cmd(C::ExtrudeBoss), "Extrudes a sketch in one or two directions to create a solid feature.")]);
            flyout(ui, cad, "boss2", on, big, &[(Icon::Revolve, "Revolved\nBoss/Base", Act::Cmd(C::RevolveBoss), "Revolves a sketch around an axis (a centerline)."), (Icon::Sweep, "Swept\nBoss/Base", Act::Cmd(C::SweepBoss), "Sweeps a closed profile along a path or a helix."), (Icon::Loft, "Lofted\nBoss/Base", Act::Cmd(C::LoftBoss), "Adds material between two or more profiles."), (Icon::Badged(&Icon::Loft, Badge::Plus), "Boundary\nBoss/Base", Act::Cmd(C::Extra(X::BoundaryBoss)), "Adds material between profiles in one direction, following curves in the other.")]);
            ui.separator();
            flyout(ui, cad, "cut", on, big, &[(Icon::Cut, "Extruded\nCut", Act::Cmd(C::ExtrudeCut), "Cuts a solid model by extruding a sketched profile.")]);
            flyout(ui, cad, "hole", on, big, &[(Icon::Hole, "Hole\nWizard", Act::Cmd(C::HoleWizard), "Inserts holes (simple, counterbore, countersink) on a planar face."), (Icon::Thread, "Thread", Act::Cmd(C::Extra(X::Thread)), "Cuts a helical thread on a shaft or in a hole.")]);
            flyout(ui, cad, "cut2", on, big, &[(Icon::RevolveCut, "Revolved\nCut", Act::Cmd(C::RevolveCut), "Cuts by revolving a sketched profile."), (Icon::SweepCut, "Swept\nCut", Act::Cmd(C::SweepCut), "Cuts by sweeping a closed profile along a path or a helix."), (Icon::LoftCut, "Lofted\nCut", Act::Cmd(C::LoftCut), "Removes material between two or more profiles."), (Icon::Badged(&Icon::LoftCut, Badge::Plus), "Boundary\nCut", Act::Cmd(C::Extra(X::BoundaryCut)), "Removes material between profiles in one direction, following curves in the other.")]);
            ui.separator();
            flyout(ui, cad, "fillet", on, big, &[(Icon::Fillet, "Fillet", Act::Cmd(C::Fillet), "Rounds edges."), (Icon::Chamfer, "Chamfer", Act::Cmd(C::Chamfer), "Bevels edges.")]);
            flyout(ui, cad, "pattern", on, big, &[(Icon::LinearPattern, "Linear\nPattern", Act::Cmd(C::LinearPattern), "Patterns features in one or two linear directions."), (Icon::CircularPattern, "Circular\nPattern", Act::Cmd(C::CircularPattern), "Patterns features around an axis."), (Icon::Mirror, "Mirror", Act::Cmd(C::Mirror), "Mirrors features (or the whole body) about a face or a plane."), (Icon::Badged(&Icon::Curve, Badge::Pattern), "Curve Driven\nPattern", Act::Cmd(C::Extra(X::CurvePattern)), "Patterns features along a sketch."), (Icon::Badged(&Icon::Point, Badge::Pattern), "Sketch Driven\nPattern", Act::Cmd(C::Extra(X::SketchPattern)), "Patterns features at the points of a sketch."), (Icon::Badged(&Icon::Table, Badge::Pattern), "Table Driven\nPattern", Act::Cmd(C::Extra(X::TablePattern)), "Patterns features or bodies at X Y points from a table."), (Icon::FillPattern, "Fill\nPattern", Act::Cmd(C::Extra(X::FillPattern)), "Fills a face or a closed sketch with features or holes."), (Icon::Badged(&Icon::LinearPattern, Badge::Text("V")), "Variable\nPattern", Act::Cmd(C::Extra(X::VariablePattern)), "Patterns a feature with dimensions that change from one instance to the next.")]);
            flyout(ui, cad, "shell", on, big, &[(Icon::Shell, "Shell", Act::Cmd(C::Shell), "Hollows out a solid body."), (Icon::Rib, "Rib", Act::Cmd(C::Extra(X::Rib)), "Adds a thin wall between an open sketch and the model."), (Icon::Wrap, "Wrap", Act::Cmd(C::Extra(X::Wrap)), "Wraps closed sketch contours onto a cylindrical face."), (Icon::Indent, "Indent", Act::Cmd(C::Extra(X::Indent)), "Forms a pocket in a body, in the shape of another body."), (Icon::Dome, "Dome", Act::Cmd(C::Extra(X::Dome)), "Adds a dome on flat faces, or presses one in.")]);
            flyout(ui, cad, "fasten", on, big, &[(Icon::Boss, "Mounting\nBoss", Act::Cmd(C::Extra(X::MountingBoss)), "Plastic parts: a boss for a screw, with a hole and fins, on a flat face."), (Icon::SnapHook, "Snap Hook", Act::Cmd(C::Extra(X::SnapHook)), "Plastic parts: a beam with a hook, to snap two parts together."), (Icon::Vent, "Vent", Act::Cmd(C::Extra(X::Vent)), "Plastic parts: rows of slots through a wall, for air."), (Icon::Lip, "Lip/Groove", Act::Cmd(C::Extra(X::LipGroove)), "Plastic parts: a lip along the rim of a shelled part, or the groove it fits in.")]);
            flyout(ui, cad, "draft", on, big, &[(Icon::Draft, "Draft", Act::Cmd(C::Extra(X::Draft)), "Tapers faces by an angle from a neutral plane, so a part comes out of its mold.")]);
            flyout(ui, cad, "flex", on, big, &[(Icon::Flex, "Flex", Act::Cmd(C::Extra(X::Flex)), "Bends, twists, tapers or stretches bodies."), (Icon::Deform, "Deform", Act::Cmd(C::Extra(X::Deform)), "Pushes bodies at a point, or carries curves onto others, smoothly around them."), (Icon::Freeform, "Freeform", Act::Cmd(C::Extra(X::Surf(mendy_document::extra::SurfOp::Freeform))), "Pushes a face out, or in, at points of it; its edges stay.")]);
            flyout(ui, cad, "bodies", on, big, &[(Icon::Split, "Split", Act::Cmd(C::Split), "Divides a body using a chain of lines, a closed sketch, a plane or a planar face."), (Icon::CopyBody, "Move/Copy\nBody", Act::Cmd(C::CopyBody), "Moves bodies, or makes separate copies of them."), (Icon::Combine, "Combine", Act::Cmd(C::Extra(X::Combine)), "Adds, subtracts or intersects bodies."), (Icon::DeleteBody, "Delete/Keep\nBody", Act::Cmd(C::Extra(X::DeleteBody)), "Deletes bodies."), (Icon::Scale, "Scale", Act::Cmd(C::Extra(X::Scale)), "Scales bodies."), (Icon::Badged(&Icon::Combine, Badge::Mid), "Intersect", Act::Cmd(C::Extra(X::Intersect)), "Divides bodies, surfaces and planes into regions and keeps the ones you want."), (Icon::Badged(&Icon::Combine, Badge::Minus), "Cavity", Act::Cmd(C::Extra(X::Cavity)), "Takes design bodies, grown for shrinkage, out of a mold body.")]);
            ui.separator();
            flyout(ui, cad, "ref", on, big, &[(Icon::Plane, "Plane", Act::Cmd(C::Extra(X::PlaneThrough)), "Creates a reference plane from up to three planes, faces, edges, sketch lines or points: offset, parallel, perpendicular, at an angle, tangent or halfway."), (Icon::Axis, "Axis", Act::Cmd(C::Extra(X::Axis)), "An axis along an edge, a cylinder, or where two planes cross."), (Icon::CoordSys, "Coordinate\nSystem", Act::Cmd(C::Extra(X::CoordSys)), "A coordinate system: an origin and the directions of X and Z."), (Icon::RefPoint, "Point", Act::Cmd(C::Extra(X::RefPoint)), "A reference point at a vertex, the middle of an edge, the center of a face, or the origin."), (Icon::ConnectPoint, "Connection\nPoint", Act::Cmd(C::Extra(X::ConnectPoint)), "Where pipes, wires and other parts connect to this part: a pipe end, a socket, a thread, a flange or a saddle.")]);
            flyout(ui, cad, "curve", on, big, &[(Icon::Helix, "Helix/\nSpiral", Act::Cmd(C::Helix), "Creates a helix on a sketched circle, to sweep along."), (Icon::Badged(&Icon::Helix, Badge::Plus), "Tapered Helix\n/ Spiral", Act::Cmd(C::Extra(X::TaperHelix)), "A helix that widens, or a flat spiral."), (Icon::Curve, "Curve Through\nXYZ Points", Act::Cmd(C::Extra(X::Curve)), "A smooth curve through typed or imported points."), (Icon::Badged(&Icon::Curve, Badge::Text("P")), "Curve Through\nReference Points", Act::Cmd(C::Extra(X::CurveRefs)), "A smooth curve through sketch points and vertices."), (Icon::Badged(&Icon::Curve, Badge::Plus), "Composite\nCurve", Act::Cmd(C::Extra(X::Composite)), "Joins sketches, curves and edges into one curve."), (Icon::SplitLine, "Split Line", Act::Cmd(C::Extra(X::SplitLine)), "Projects a sketch onto faces, dividing them in two."), (Icon::Badged(&Icon::Curve, Badge::Down), "Projected\nCurve", Act::Cmd(C::Extra(X::ProjectedCurve)), "A sketch carried onto faces, as a curve in space to sweep along.")]);
            let _ = in_sketch;
        }
        CmTab::Sketch if crate::sketch3d::active(cad) => sketch3d_ribbon(ui, cad, big),
        CmTab::Sketch => {
            // (While the AI draws one, the tools it uses look as they are then.)
            let in_sketch = in_sketch || cad.ai.sketch.is_some();
            let sk_icon = if in_sketch { Icon::ExitSketch } else { Icon::Sketch };
            if icon_button(ui, sk_icon, big, Some(if in_sketch { "Exit\nSketch" } else { "Sketch" }), false, cad.pm.is_none(), "Creates a new sketch, or edits an existing sketch.").clicked() {
                sketch_button(cad);
            }
            if icon_button(ui, Icon::Sketch3d, big, Some("3D\nSketch"), false, cad.pm.is_none() && !in_sketch && !cad.in_assembly() && !crate::assembly::layout::active(cad), "Lines in space, not on a plane: paths for sweeps, pipes and weldment frames.").clicked() {
                commands::start_command(cad, CadCmd::Extra(mendy_document::extra::ExtraKind::Sketch3d));
            }
            if icon_button(ui, Icon::SmartDim, big, Some("Smart\nDimension"), tool == Some(SketchTool::SmartDim), in_sketch, "Creates a dimension for one or more selected entities.").clicked() {
                set_tool(cad, SketchTool::SmartDim);
            }
            ui.separator();
            let t = |ui: &mut egui::Ui, cad: &mut Cad, i: Icon, l: &str, st: SketchTool, tip: &str| {
                if icon_button(ui, i, big * 0.8, Some(l), tool == Some(st), in_sketch, tip).clicked() {
                    set_tool(cad, st);
                }
            };
            let _ = &t;
            use mendy_document::shapes::Shape as S;
            type T = SketchTool;
            let (on, sz) = (in_sketch, big * 0.8);
            flyout(ui, cad, "line", on, sz, &[(Icon::Line, "Line", Act::Tool(T::Line), "Sketches a line. Press A for a tangent arc."), (Icon::Centerline, "Centerline", Act::Tool(T::Centerline), "Sketches a construction line."), (Icon::MidLine, "Midpoint\nLine", Act::Tool(T::Shape(S::MidpointLine)), S::MidpointLine.hint()), (Icon::JogLine, "Jog\nLine", Act::Tool(T::Shape(S::JogLine)), S::JogLine.hint())]);
            flyout(ui, cad, "rect", on, sz, &[
                (Icon::Rect, "Corner\nRectangle", Act::Tool(T::CornerRect), "Click two opposite corners."),
                (Icon::CenterRect, "Center\nRectangle", Act::Tool(T::CenterRect), "Click the center, then a corner."),
                (Icon::Rect3, "3 Point Corner\nRectangle", Act::Tool(T::Shape(S::Rect3Corner)), S::Rect3Corner.hint()),
                (Icon::Rect3Center, "3 Point Center\nRectangle", Act::Tool(T::Shape(S::Rect3Center)), S::Rect3Center.hint()),
                (Icon::Parallelogram, "Parallelogram", Act::Tool(T::Shape(S::Parallelogram)), S::Parallelogram.hint()),
            ]);
            flyout(ui, cad, "slot", on, sz, &[
                (Icon::Slot, "Straight\nSlot", Act::Tool(T::Slot), "Click both centers, then the width."),
                (Icon::Slot, "Centerpoint\nSlot", Act::Tool(T::Shape(S::SlotCenter)), S::SlotCenter.hint()),
                (Icon::SlotArc, "3 Point\nArc Slot", Act::Tool(T::Shape(S::SlotArc3)), S::SlotArc3.hint()),
                (Icon::SlotArc, "Centerpoint\nArc Slot", Act::Tool(T::Shape(S::SlotArc)), S::SlotArc.hint()),
            ]);
            flyout(ui, cad, "circle", on, sz, &[(Icon::Circle, "Circle", Act::Tool(T::Circle), "Click the center, then the radius."), (Icon::PerimeterCircle, "Perimeter\nCircle", Act::Tool(T::Shape(S::PerimeterCircle)), S::PerimeterCircle.hint())]);
            flyout(ui, cad, "arc", on, sz, &[(Icon::Arc, "Centerpoint\nArc", Act::Tool(T::Arc), "Click the center, the start, then the end."), (Icon::TangentArc, "Tangent\nArc", Act::Tool(T::TangentArc), "Click the end of a line or arc, then the end of the new arc."), (Icon::Arc3, "3 Point\nArc", Act::Tool(T::Shape(S::Arc3)), S::Arc3.hint())]);
            flyout(ui, cad, "ellipse", on, sz, &[(Icon::Ellipse, "Ellipse", Act::Tool(T::Shape(S::Ellipse)), S::Ellipse.hint()), (Icon::PartialEllipse, "Partial\nEllipse", Act::Tool(T::Shape(S::PartialEllipse)), S::PartialEllipse.hint()), (Icon::Parabola, "Parabola", Act::Tool(T::Shape(S::Parabola)), S::Parabola.hint()), (Icon::Conic, "Conic", Act::Tool(T::Shape(S::Conic)), S::Conic.hint())]);
            flyout(ui, cad, "polygon", on, sz, &[(Icon::Polygon, "Polygon", Act::Tool(T::Shape(S::Polygon)), S::Polygon.hint())]);
            flyout(ui, cad, "spline", on, sz, &[(Icon::Spline, "Spline", Act::Tool(T::Spline), "Sketches a smooth curve through points."), (Icon::Badged(&Icon::Curve, Badge::Text("f")), "Equation\nDriven Curve", Act::Curve, "Draws a curve y = f(x), or x and y by a parameter t.")]);
            flyout(ui, cad, "point", on, sz, &[(Icon::Point, "Point", Act::Tool(T::Point), "Sketches a point."), (Icon::Text, "Text", Act::Tool(T::Text), "Sketches text that can be extruded or cut. Supports variables.")]);
            ui.separator();
            flyout(ui, cad, "skfillet", on, sz, &[(Icon::SkFillet, "Sketch\nFillet", Act::Tool(T::Fillet), "Rounds the corner of two lines."), (Icon::Badged(&Icon::Chamfer, Badge::Sketch), "Sketch\nChamfer", Act::Tool(T::Chamfer), "Bevels the corner of two lines.")]);
            flyout(ui, cad, "trim", on, sz, &[(Icon::Trim, "Trim\nEntities", Act::Tool(T::Trim), "Click a segment to remove it up to its intersections."), (Icon::Extend, "Extend\nEntities", Act::Tool(T::Extend), "Click a line or arc near the end to extend it to the next entity."), (Icon::Badged(&Icon::Split, Badge::Sketch), "Split\nEntities", Act::Tool(T::SplitEnt), "Click a line or arc to divide it there."), (Icon::Segment, "Segment", Act::Tool(T::Segment), "Marks a line, arc or circle with points equally spaced, or divides it into equal parts.")]);
            flyout(ui, cad, "convert", on, sz, &[(Icon::Convert, "Convert\nEntities", Act::Tool(T::Convert), "Projects model edges onto the sketch plane.")]);
            flyout(ui, cad, "offset", on, sz, &[(Icon::Offset, "Offset\nEntities", Act::Tool(T::Offset), "Offsets a chain of entities.")]);
            flyout(ui, cad, "mirror", on, sz, &[(Icon::Badged(&Icon::Mirror, Badge::Sketch), "Mirror\nEntities", Act::Mirror, "Mirrors entities about a line, a model edge or a plane."), (Icon::Badged(&Icon::LinearPattern, Badge::Sketch), "Linear Sketch\nPattern", Act::Xf(Xform::Linear), "Repeats entities in a row."), (Icon::Badged(&Icon::CircularPattern, Badge::Sketch), "Circular Sketch\nPattern", Act::Xf(Xform::Circular), "Repeats entities around a center.")]);
            flyout(ui, cad, "move", on, sz, &[(Icon::Badged(&Icon::Move, Badge::Sketch), "Move\nEntities", Act::Xf(Xform::Move), "Moves entities."), (Icon::Badged(&Icon::CopyBody, Badge::Sketch), "Copy\nEntities", Act::Xf(Xform::Copy), "Copies entities."), (Icon::Rotate, "Rotate\nEntities", Act::Xf(Xform::Rotate), "Rotates entities."), (Icon::Badged(&Icon::Scale, Badge::Sketch), "Scale\nEntities", Act::Xf(Xform::Scale), "Scales entities.")]);
            ui.separator();
            if icon_button(ui, Icon::Construction, big * 0.8, Some("Construction\nGeometry"), false, cad.sketch.is_some() && !cad.selection.is_empty(), "Toggles selected entities between sketch and construction geometry.").clicked() {
                toggle_construction(cad);
            }
            flyout(ui, cad, "relations", on, sz, &[
                (Icon::Relations, "Display/Delete\nRelations", Act::Relations, "Lists the relations of the sketch."),
                (Icon::Badged(&Icon::Relations, Badge::Eye), "Show/Hide\nRelations", Act::ShowRelations, "Shows or hides the relation symbols."),
                (Icon::Badged(&Icon::SmartDim, Badge::Auto), "Fully Define\nSketch", Act::FullyDefine, "Adds the relations and dimensions that are missing."),
                (Icon::Badged(&Icon::Check2, Badge::Wrench), "Repair\nSketch", Act::Repair, "Finds gaps, small, overlapping and crossing entities, shows them one by one, and closes them."),
            ]);
        }
        CmTab::Surfaces => {
            use mendy_document::extra::ExtraKind as X;
            let on = cad.pm.is_none();
            use mendy_document::extra::SurfOp as S;
            let a = |o: S| Act::Cmd(CadCmd::Extra(X::Surf(o)));
            flyout(ui, cad, "surf", on, big, &[(Icon::SurfExtrude, "Extruded\nSurface", Act::Cmd(CadCmd::Extra(X::SurfaceExtrude)), "Extrudes an open or closed sketch into a surface.")]);
            flyout(ui, cad, "surf_rev", on, big, &[(Icon::Badged(&Icon::Revolve, Badge::Surface), "Revolved\nSurface", a(S::Revolve), "Revolves a sketch about its centerline into a surface.")]);
            flyout(ui, cad, "surf_sweep", on, big, &[(Icon::Badged(&Icon::Sweep, Badge::Surface), "Swept\nSurface", a(S::Sweep), "Sweeps a sketch along a path.")]);
            flyout(ui, cad, "surf_loft", on, big, &[(Icon::Badged(&Icon::Loft, Badge::Surface), "Lofted\nSurface", a(S::Loft), "A surface through several sketches."), (Icon::SurfBoundary, "Boundary\nSurface", a(S::Boundary), "A surface through curves of two directions.")]);
            flyout(ui, cad, "surf_fill", on, big, &[(Icon::SurfFill, "Filled\nSurface", a(S::Fill), "Fills an opening, also smoothly from the faces around it."), (Icon::Freeform, "Freeform", a(S::Freeform), "Pushes a face out, or in, at points of it."), (Icon::SurfPlanar, "Planar\nSurface", a(S::Planar), "A flat surface within closed sketches or edges.")]);
            flyout(ui, cad, "surf_off", on, big, &[(Icon::SurfOffset, "Offset\nSurface", a(S::Offset), "Copies faces at a distance."), (Icon::Badged(&Icon::SurfOffset, Badge::Mid), "Mid\nSurface", a(S::MidSurface), "A surface between two faces that lie opposite each other.")]);
            flyout(ui, cad, "surf_ruled", on, big, &[(Icon::SurfRuled, "Ruled\nSurface", a(S::Ruled), "A straight surface along edges, to a distance."), (Icon::Badged(&Icon::SurfRuled, Badge::Text("R")), "Radiate\nSurface", a(S::Radiate), "A surface out from edges, parallel to a plane.")]);
            ui.separator();
            flyout(ui, cad, "delface", on, big, &[(Icon::DeleteFace, "Delete\nFace", Act::Cmd(CadCmd::Extra(X::DeleteFace)), "Deletes faces, and can patch the body afterwards."), (Icon::MoveFace, "Move\nFace", Act::Cmd(CadCmd::Extra(X::MoveFace)), "Offsets, translates or rotates faces of a solid, without a sketch."), (Icon::ReplaceFace, "Replace\nFace", a(S::ReplaceFace), "Moves a flat face of a solid to a surface.")]);
            flyout(ui, cad, "surf_ext", on, big, &[(Icon::Badged(&Icon::Extend, Badge::Surface), "Extend\nSurface", a(S::Extend), "Carries a surface on past its edges.")]);
            flyout(ui, cad, "surf_trim", on, big, &[(Icon::Badged(&Icon::Trim, Badge::Surface), "Trim\nSurface", a(S::Trim), "Cuts surfaces off at a surface, a plane or a sketch."), (Icon::SurfUntrim, "Untrim\nSurface", a(S::Untrim), "Closes the holes of a surface, or undoes all that was trimmed.")]);
            flyout(ui, cad, "surf_knit", on, big, &[(Icon::Knit, "Knit\nSurface", a(S::Knit), "Joins surfaces into one, or into a solid.")]);
            flyout(ui, cad, "thicken", on, big, &[(Icon::Thicken, "Thicken", Act::Cmd(CadCmd::Extra(X::Thicken)), "Makes a solid from a surface."), (Icon::Badged(&Icon::Thicken, Badge::Minus), "Thickened\nCut", a(S::ThickenCut), "Cuts solids with a thickened surface.")]);
            flyout(ui, cad, "surf_cut", on, big, &[(Icon::SurfCut, "Cut With\nSurface", a(S::CutWith), "Cuts solids off at a surface or a plane.")]);
            ui.separator();
            flyout(ui, cad, "delbody", on, big, &[(Icon::DeleteBody, "Delete/Keep\nBody", Act::Cmd(CadCmd::Extra(X::DeleteBody)), "Deletes solid or surface bodies.")]);
        }
        CmTab::Sheet => {
            use mendy_document::extra::ExtraKind as X;
            let on = cad.pm.is_none();
            flyout(ui, cad, "sheetbase", on, big, &[(Icon::SheetBase, "Base Flange\n/Tab", Act::Cmd(CadCmd::Extra(X::SheetBase)), "Begins a sheet metal part: a plate, or a bent strip along an open sketch. Arcs of it are rolled.")]);
            flyout(ui, cad, "loftedbend", on, big, &[(Icon::LoftedBend, "Lofted\nBend", Act::Cmd(CadCmd::Extra(X::LoftedBend)), "A hood or a transition: a sheet from one closed outline to another.")]);
            flyout(ui, cad, "convertsheet", on, big, &[(Icon::ConvertSheet, "Convert to\nSheet Metal", Act::Cmd(CadCmd::Extra(X::ConvertSheet)), "Makes sheet metal of a solid with thin flat walls (a shelled box): sharp corners become bends (Insert Bends), the others are ripped.")]);
            flyout(ui, cad, "flange", on, big, &[(Icon::EdgeFlange, "Edge\nFlange", Act::Cmd(CadCmd::Extra(X::EdgeFlange)), "Adds flanges along edges of the sheet. At 180 degrees it is a hem."), (Icon::Badged(&Icon::EdgeFlange, Badge::Text("H")), "Hem", Act::Cmd(CadCmd::Extra(X::Hem)), "Folds an edge of the sheet back on itself, closed or open.")]);
            flyout(ui, cad, "miter", on, big, &[(Icon::MiterFlange, "Miter\nFlange", Act::Cmd(CadCmd::Extra(X::MiterFlange)), "Carries a profile of lines and arcs along edges of the sheet, mitered where the edges meet. Click an edge to draw the profile.")]);
            flyout(ui, cad, "sweptflange", on, big, &[(Icon::SweptFlange, "Swept\nFlange", Act::Cmd(CadCmd::Extra(X::SweptFlange)), "Carries an open profile of lines along edges of the sheet: a flange for each line, a bend at each corner.")]);
            flyout(ui, cad, "bend", on, big, &[(Icon::SketchedBend, "Sketched\nBend", Act::Cmd(CadCmd::Extra(X::SketchedBend)), "Bends the sheet along a line drawn on it.")]);
            flyout(ui, cad, "jog", on, big, &[(Icon::Jog, "Jog", Act::Cmd(CadCmd::Extra(X::Jog)), "Sets a part of the sheet off by a distance, with two bends.")]);
            flyout(ui, cad, "closedcorner", on, big, &[(Icon::ClosedCorner, "Closed\nCorner", Act::Cmd(CadCmd::Extra(X::ClosedCorner)), "Runs flanges that meet at a corner on to each other, a gap apart.")]);
            flyout(ui, cad, "unfold", on, big, &[(Icon::Unfold, "Unfold", Act::Cmd(CadCmd::Extra(X::Unfold)), "Lays bends flat, so that a cut can be made across them."), (Icon::Fold, "Fold", Act::Cmd(CadCmd::Extra(X::Fold)), "Bends back what Unfold laid flat, with the cuts made since.")]);
            flyout(ui, cad, "tabslot", on, big, &[(Icon::TabSlot, "Tab and\nSlot", Act::Cmd(CadCmd::Extra(X::TabSlot)), "Tabs on the edge of one body where it stands on another, and slots for them.")]);
            flyout(ui, cad, "form", on, big, &[(Icon::Form, "Forming\nTool", Act::Cmd(CadCmd::Extra(X::Form)), "Presses louvers, domed louvers, beads or dimples into the sheet.")]);
            flyout(ui, cad, "sheetgusset", on, big, &[(Icon::SheetGusset, "Sheet Metal\nGusset", Act::Cmd(CadCmd::Extra(X::SheetGusset)), "Presses a gusset over a bend, to stiffen it.")]);
            ui.separator();
            let flat = commands::flat_pattern(cad);
            if icon_button(ui, Icon::Flatten, big, Some("Flatten"), flat.is_some_and(|f| f.1), on && cad.sketch.is_none(), "Shows the sheet unbent, or bent again.").clicked() {
                commands::toggle_flat(cad);
            }
            if icon_button(ui, Icon::Drawing, big, Some("Flat Pattern\nDXF"), false, on, "Writes the outline and the bend lines of the flat sheet to a DXF file.").clicked() {
                cad.export_flat = true;
            }
        }
        CmTab::Weldments => {
            use mendy_document::extra::ExtraKind as X;
            let on = cad.pm.is_none();
            let sk_icon = if in_sketch { Icon::ExitSketch } else { Icon::Sketch };
            if icon_button(ui, sk_icon, big, Some(if in_sketch { "Exit\nSketch" } else { "Sketch" }), false, cad.pm.is_none(), "Draw the frame with lines; members go along them.").clicked() {
                sketch_button(cad);
            }
            ui.separator();
            if icon_button(ui, Icon::Sketch3d, big, Some("3D\nSketch"), false, on && !in_sketch, "Lines in space for the frame, not on one plane.").clicked() {
                commands::start_command(cad, CadCmd::Extra(X::Sketch3d));
            }
            flyout(ui, cad, "member", on, big, &[(Icon::Member, "Structural\nMember", Act::Cmd(CadCmd::Extra(X::Member)), "Tubes, pipes, angles, channels or beams along the lines of sketches, mitered or butted at the corners. One body each.")]);
            flyout(ui, cad, "trim", on, big, &[(Icon::TrimMember, "Trim/Extend", Act::Cmd(CadCmd::Extra(X::TrimExtend)), "Cuts members back to a face or plane, or runs them on to it.")]);
            flyout(ui, cad, "endcap", on, big, &[(Icon::EndCap, "End\nCap", Act::Cmd(CadCmd::Extra(X::EndCap)), "Closes the open end of a tube with a plate.")]);
            flyout(ui, cad, "gusset", on, big, &[(Icon::Gusset, "Gusset", Act::Cmd(CadCmd::Extra(X::Gusset)), "A triangular plate where two flat faces meet, if wanted with tabs, and slots cut for them.")]);
            flyout(ui, cad, "weldbead", on, big, &[(Icon::Badged(&Icon::Gusset, Badge::Text("W")), "Weld\nBead", Act::Cmd(CadCmd::Extra(X::WeldBead)), "A fillet weld along the inside corners where two sets of faces meet.")]);
            ui.separator();
            if icon_button(ui, Icon::Table, big, Some("Cut\nList"), cad.cut_list_open, true, "The members, grouped by profile and length, with how many of each.").clicked() {
                cad.cut_list_open = !cad.cut_list_open;
            }
            if icon_button(ui, Icon::Badged(&Icon::Member, Badge::Text("+")), big, Some("Save\nProfile"), cad.weld_profile.is_some(), !in_sketch, "Saves a closed sketch as a profile of your own for Structural Member.").clicked() {
                if cad.weld_profile.take().is_none() {
                    crate::weld_profiles::open(cad, None);
                }
            }
        }
        CmTab::Simulation => crate::sim::ribbon(ui, cad, big),
        CmTab::Cam => crate::cam::ribbon(ui, cad, big),
        CmTab::Render => crate::photo::ribbon(ui, cad, big),
        CmTab::Plugins => {
            if !crate::plugins::has_ribbon() {
                ui.label(egui::RichText::new("No plugins with buttons. Find some in Tools > Options > Plugins.").weak());
            }
        }
        CmTab::Evaluate => {
            use crate::evaluate::Colors;
            let b = |ui: &mut egui::Ui, i: Icon, l: &str, on: bool, tip: &str| icon_button(ui, i, big, Some(l), on, true, tip).clicked();
            if b(ui, Icon::Measure, "Measure", cad.eval.measure, "Measures edges, faces and vertices, and the distances between them.") {
                cad.eval.measure = !cad.eval.measure;
                cad.eval.points.clear();
                cad.selection.clear();
            }
            if b(ui, Icon::MassProps, "Mass\nProperties", cad.mass_props, "Mass, volume, center of mass and moments of inertia.") {
                cad.mass_props = !cad.mass_props;
            }
            if b(ui, Icon::Section, "Section\nView", cad.eval.section.is_some(), "Cuts the display of the model with a plane.") {
                cad.eval.toggle_section();
            }
            ui.separator();
            if b(ui, Icon::Badged(&Icon::Combine, Badge::Search), "Interference\nDetection", cad.eval.clash, "Finds bodies that overlap.") {
                cad.eval.clash = !cad.eval.clash;
            }
            if b(ui, Icon::Badged(&Icon::Measure, Badge::Search), "Clearance\nVerification", cad.eval.clearance, "Finds bodies nearer to each other than a clearance.") {
                cad.eval.clearance = !cad.eval.clearance;
            }
            if b(ui, Icon::Part, "Compare\nDocuments", cad.eval.compared.is_some(), "What this part has that another version of it has not, and the other way round.") {
                crate::evaluate::start_compare(cad);
            }
            if b(ui, Icon::Check2, "Check", cad.eval.check, "Looks for problems in the geometry.") {
                cad.eval.check = !cad.eval.check;
            }
            if b(ui, Icon::Badged(&Icon::Draft, Badge::Search), "Draft\nAnalysis", cad.eval.colors == Some(Colors::Draft), "Colors the faces by their draft.") {
                cad.eval.toggle_colors(Colors::Draft);
            }
            if b(ui, Icon::Badged(&Icon::Shell, Badge::Search), "Thickness\nAnalysis", cad.eval.colors == Some(Colors::Thickness), "Colors the places that are too thin.") {
                cad.eval.toggle_colors(Colors::Thickness);
            }
            if b(ui, Icon::Zebra, "Zebra\nStripes", cad.eval.colors == Some(Colors::Zebra), "Stripes on the faces: they run on smoothly across smooth edges, and break where faces only touch.") {
                cad.eval.toggle_colors(Colors::Zebra);
            }
            if b(ui, Icon::Curvature, "Curvature", cad.eval.colors == Some(Colors::Curvature), "Colors the faces by how curved they are.") {
                cad.eval.toggle_colors(Colors::Curvature);
            }
            ui.separator();
            if b(ui, Icon::Perf, "Performance\nEvaluation", cad.eval.perf, "How long each feature takes to rebuild.") {
                cad.eval.perf = !cad.eval.perf;
            }
            if b(ui, Icon::Equation, "Equations", cad.equations_open, "Global variables, text variables and equations.") {
                cad.equations_open = !cad.equations_open;
            }
        }
    }
}

/// What a toolbar button does.
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Tool(SketchTool),
    Cmd(CadCmd),
    Mirror,
    Xf(Xform),
    Curve,
    Relations,
    ShowRelations,
    FullyDefine,
    Repair,
}

fn act_active(cad: &Cad, a: Act) -> bool {
    let tool = cad.sketch.as_ref().map(|s| s.tool);
    match a {
        Act::Tool(t) => tool == Some(t),
        Act::Cmd(c) => cad.pm.as_ref().is_some_and(|p| p.cmd == c),
        Act::Mirror => tool == Some(SketchTool::Mirror),
        Act::Xf(k) => tool == Some(SketchTool::Xform(k)),
        Act::Curve => cad.eval.curve_open,
        Act::Relations => cad.eval.relations,
        Act::Repair => cad.repair.is_some(),
        Act::ShowRelations | Act::FullyDefine => false,
    }
}

fn run_act(cad: &mut Cad, a: Act) {
    // The sketch tools are on for the AI now, which draws.
    if cad.sketch.is_none() && cad.ai.sketch.is_some() && !matches!(a, Act::Cmd(_)) {
        return;
    }
    match a {
        Act::Tool(t) => set_tool(cad, t),
        Act::Cmd(c) => commands::start_command(cad, c),
        Act::Mirror => sketch_mode::mirror_selected(cad),
        Act::Xf(k) => sketch_mode::start_xform(cad, k),
        Act::Curve => cad.eval.curve_open = !cad.eval.curve_open,
        Act::Relations => cad.eval.relations = !cad.eval.relations,
        Act::ShowRelations => cad.show_relations = !cad.show_relations,
        Act::FullyDefine => crate::extra_ui::fully_define(cad),
        Act::Repair => crate::repair_ui::toggle(cad),
    }
}

/// Toolbar button with a dropdown of related tools. The button shows, and
/// repeats, the one used last.
fn flyout(ui: &mut egui::Ui, cad: &mut Cad, key: &'static str, enabled: bool, size: f32, items: &[(Icon, &str, Act, &str)]) {
    let shown: Vec<(Icon, &str, &str)> = items.iter().map(|i| (i.0, i.1, i.3)).collect();
    let active: Vec<bool> = items.iter().map(|i| act_active(cad, i.2)).collect();
    if let Some(i) = flyout_pick(ui, &mut cad.fly, key, enabled, size, &shown, &active) {
        run_act(cad, items[i].2);
    }
}

/// A button of the CommandManager with a dropdown of others (the last one
/// chosen shows): the one clicked, if any. `active` says which are on.
pub fn flyout_pick(ui: &mut egui::Ui, fly: &mut std::collections::HashMap<&'static str, usize>, key: &'static str, enabled: bool, size: f32, items: &[(Icon, &str, &str)], active: &[bool]) -> Option<usize> {
    if let Some(i) = items.iter().position(|i| crate::search::wanted(i.1)) {
        fly.insert(key, i);
    }
    let idx = fly.get(key).copied().unwrap_or(0).min(items.len() - 1);
    let (icon, label, tip) = items[idx];
    let on = |i: usize| active.get(i).copied().unwrap_or(false);
    let any = (0..items.len()).any(on);
    let mut chosen = None;
    let old = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = 0.0;
    // One frame behind the button and its arrow.
    let frame = ui.painter().add(egui::Shape::Noop);
    let main = crate::icons::bare_button(ui, icon, size, Some(label), enabled || any, tip);
    // The others of the dropdown can be found by Search Commands as well.
    for (i, (icon, label, tip)) in items.iter().enumerate() {
        if i != idx {
            crate::search::seen(ui, "", label, main.rect);
            if crate::search::note(Some(label), tip, Some(*icon), enabled) {
                chosen = Some(i);
            }
        }
    }
    let mut whole = main.rect;
    let mut hot = main.hovered() && (enabled || any);
    if items.len() > 1 {
        let (r, arrow) = ui.allocate_exact_size(vec2(13.0, main.rect.height()), egui::Sense::click());
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&arrow));
        hot |= enabled && (arrow.hovered() || open);
        whole = whole.union(r);
        if hot {
            // Thin line between the two parts.
            ui.painter().vline(r.left(), r.y_range().shrink(4.0), Stroke::new(1.0, Color32::from_rgb(160, 200, 235)));
        }
        let c = pos2(r.center().x, r.top() + size / 2.0 + 3.0);
        let col = if enabled { Color32::from_rgb(60, 65, 75) } else { Color32::from_rgb(180, 180, 180) };
        ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-3.5, -2.0), c + vec2(3.5, -2.0), c + vec2(0.0, 2.5)], col, Stroke::NONE));
        if enabled {
            egui::Popup::menu(&arrow).show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, (icon, label, tip)) in items.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(230.0, 27.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 2.0, Color32::from_rgb(214, 230, 248));
                    } else if on(i) {
                        ui.painter().rect_filled(r, 2.0, Color32::from_rgb(232, 240, 250));
                    }
                    paint(ui.painter(), ERect::from_center_size(pos2(r.left() + 16.0, r.center().y), egui::Vec2::splat(21.0)), *icon, true);
                    ui.painter().text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, label.replace('\n', " "), FontId::proportional(12.5), Color32::from_rgb(25, 25, 25));
                    if resp.on_hover_text(*tip).clicked() {
                        chosen = Some(i);
                        ui.close();
                    }
                }
            });
        }
    }
    if let Some(s) = crate::icons::button_frame(whole, any, hot) {
        ui.painter().set(frame, s);
    }
    ui.spacing_mut().item_spacing.x = old;
    if let Some(i) = chosen {
        fly.insert(key, i);
        Some(i)
    } else if main.clicked() && enabled {
        Some(idx)
    } else {
        None
    }
}

fn shape_icon(s: mendy_document::shapes::Shape) -> Icon {
    use mendy_document::shapes::Shape as S;
    match s {
        S::MidpointLine => Icon::MidLine,
        S::Rect3Corner => Icon::Rect3,
        S::Rect3Center => Icon::Rect3Center,
        S::Parallelogram => Icon::Parallelogram,
        S::PerimeterCircle => Icon::PerimeterCircle,
        S::Arc3 => Icon::Arc3,
        S::SlotCenter => Icon::Slot,
        S::SlotArc3 | S::SlotArc => Icon::SlotArc,
        S::Polygon => Icon::Polygon,
        S::Ellipse => Icon::Ellipse,
        S::PartialEllipse => Icon::PartialEllipse,
        S::Parabola => Icon::Parabola,
        S::Conic => Icon::Conic,
        S::JogLine => Icon::JogLine,
    }
}

fn xform_icon(k: Xform) -> Icon {
    match k {
        Xform::Move => Icon::Move,
        Xform::Copy => Icon::CopyBody,
        Xform::Rotate => Icon::Rotate,
        Xform::Scale => Icon::Scale,
        Xform::Linear => Icon::LinearPattern,
        Xform::Circular => Icon::CircularPattern,
    }
}

/// A sketch tool's title and icon; none for plain selecting.
pub(crate) fn tool_name(tool: SketchTool) -> Option<(&'static str, Icon)> {
    Some(match tool {
        SketchTool::Line => ("Insert Line", Icon::Line),
        SketchTool::Centerline => ("Insert Centerline", Icon::Centerline),
        SketchTool::Circle => ("Circle", Icon::Circle),
        SketchTool::Arc => ("Arc", Icon::Arc),
        SketchTool::CornerRect => ("Rectangle", Icon::Rect),
        SketchTool::CenterRect => ("Rectangle", Icon::CenterRect),
        SketchTool::Point => ("Point", Icon::Point),
        SketchTool::SmartDim => ("Dimension", Icon::SmartDim),
        SketchTool::Trim => ("Trim", Icon::Trim),
        SketchTool::TangentArc => ("Arc", Icon::TangentArc),
        SketchTool::Fillet => ("Sketch Fillet", Icon::SkFillet),
        SketchTool::Offset => ("Offset Entities", Icon::Offset),
        SketchTool::Convert => ("Convert Entities", Icon::Convert),
        SketchTool::Text => ("Sketch Text", Icon::Text),
        SketchTool::Slot => ("Slot", Icon::Slot),
        SketchTool::Mirror => ("Mirror", Icon::Mirror),
        SketchTool::Shape(k) => (k.label(), shape_icon(k)),
        SketchTool::Chamfer => ("Sketch Chamfer", Icon::Chamfer),
        SketchTool::Extend => ("Extend", Icon::Extend),
        SketchTool::SplitEnt => ("Split Entities", Icon::Split),
        SketchTool::Segment => ("Segment", Icon::Segment),
        SketchTool::Xform(k) => (tool.label(), xform_icon(k)),
        SketchTool::Spline => ("Spline", Icon::Spline),
        SketchTool::Select => return None,
    })
}

fn toggle_construction(cad: &mut Cad) {
    let ents: Vec<usize> = cad.selection.iter().filter_map(|s| if let Sel::SkEntity(e) = s { Some(*e) } else { None }).collect();
    if ents.is_empty() {
        return;
    }
    cad.checkpoint();
    if let Some(sk) = cad.active_sketch_mut() {
        for e in ents {
            sk.entities[e].construction = !sk.entities[e].construction;
        }
    }
}

// ---------------------------------------------------------------------
// Status bar
// ---------------------------------------------------------------------

fn status_bar(ui: &mut egui::Ui, cad: &mut Cad) {
    egui::Panel::bottom("status").frame(egui::Frame::new().fill(Color32::from_rgb(232, 234, 238)).inner_margin(egui::Margin::symmetric(8, 3))).show(ui, |ui| {
        ui.horizontal(|ui| {
            let msg = if cad.status.is_empty() { hint(cad) } else { cad.status.clone() };
            ui.label(egui::RichText::new(msg).size(12.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !cad.home {
                    crate::units::chooser(ui, cad);
                    ui.separator();
                }
                #[cfg(not(target_arch = "wasm32"))]
                crate::mcp::badge(ui);
                if let Some(e) = cad.eq_errors.first().cloned() {
                    // Says what is wrong and where; a click shows it.
                    let more = cad.eq_errors.len() - 1;
                    let short: String = if e.chars().count() > 70 { format!("{}…", e.chars().take(70).collect::<String>()) } else { e.clone() };
                    let text = if more > 0 { format!("(!) Equation error: {short}  (+{more})") } else { format!("(!) Equation error: {short}") };
                    let r = ui.add(egui::Label::new(egui::RichText::new(text).size(12.0).color(Color32::from_rgb(200, 0, 0))).sense(egui::Sense::click()));
                    if r.on_hover_text(format!("{}\n\nClick to open the Equations and select where it is.", cad.eq_errors.join("\n"))).clicked() {
                        if let Some(id) = cad.doc.equation_error_feature(&e) {
                            cad.selection = vec![Sel::Feature(id)];
                        }
                        cad.equations_open = true;
                    }
                    ui.separator();
                }
                if let Some(s) = &cad.sketch {
                    ui.label(egui::RichText::new(format!("Editing {}", cad.feature_name(s.feature))).size(12.0));
                    ui.separator();
                    if let Some(sk) = cad.active_sketch() {
                        let (txt, col) = match sk.state() {
                            DefinitionState::UnderDefined => ("Under Defined", Color32::from_rgb(0, 40, 200)),
                            DefinitionState::FullyDefined => ("Fully Defined", Color32::BLACK),
                            DefinitionState::OverDefined => ("Over Defined", Color32::from_rgb(200, 0, 0)),
                        };
                        ui.label(egui::RichText::new(txt).size(12.0).color(col).strong());
                        ui.separator();
                    }
                    if let Some(c) = cad.cursor_sk {
                        ui.label(egui::RichText::new(format!("{}{u}   {}{u}   0{u}", fmt_mm(c.x), fmt_mm(c.y), u = crate::units::sym())).size(12.0).monospace());
                    }
                } else if !cad.home {
                    ui.label(egui::RichText::new(format!("Editing {}", cad.doc.name)).size(12.0));
                    if !cad.out.errors.is_empty() {
                        ui.separator();
                        ui.label(egui::RichText::new(format!("(!) {} rebuild error(s)", cad.out.errors.len())).size(12.0).color(Color32::from_rgb(200, 0, 0)));
                    }
                    // What is selected, measured.
                    if let Some(m) = crate::evaluate::short(cad) {
                        ui.separator();
                        ui.label(egui::RichText::new(m).size(12.0).strong());
                    }
                }
            });
        });
    });
}

fn hint(cad: &Cad) -> String {
    if let Some(s) = &cad.sketch {
        return match s.tool {
            SketchTool::Line | SketchTool::Centerline => "Click to start, click to continue the chain. Press A (or return to the start point) for a tangent arc. Double-click or Esc to end.".into(),
            SketchTool::Circle => "Click the center, then click to set the radius.".into(),
            SketchTool::Arc => "Click the center, the start point, then the end point.".into(),
            SketchTool::CornerRect => "Click the first corner, then the opposite corner.".into(),
            SketchTool::CenterRect => "Click the center, then a corner.".into(),
            SketchTool::Point => "Click to place points.".into(),
            SketchTool::SmartDim => "Select one or two entities, then click to place the dimension.".into(),
            SketchTool::TangentArc => "Click the end point of a line or arc, then the end of the tangent arc.".into(),
            SketchTool::Fillet => "Click corners, two lines each, or inside a closed contour for all of its corners; then OK (Enter or right-click).".into(),
            SketchTool::Offset if !s.ts.offset_picks.is_empty() && !cad.offset_silhouette => "Click more entities (Ctrl: inside another closed contour), or beside them for the side; then OK (Enter or right-click).".into(),
            SketchTool::Offset => "Click the entities, inside a closed contour, model faces or text to offset, or drag a box; then OK (Enter or right-click).".into(),
            SketchTool::Shape(k) => k.hint().into(),
            SketchTool::Chamfer => "Click corners, two lines each, or inside a closed contour for all of its corners; then OK (Enter or right-click).".into(),
            SketchTool::SplitEnt => "Click a line or arc where it should be divided.".into(),
            SketchTool::Segment => "Click a line, an arc or a circle to mark or divide it equally.".into(),
            SketchTool::Extend => "Click a line or arc near the end to extend.".into(),
            t if cad.xform.placing(t) => if cad.xform.pick == PatPick::To { "Click where the start point goes." } else { "Click the point to move from." }.into(),
            SketchTool::Xform(Xform::Move | Xform::Copy) if cad.xform.from_to => "Click or box-select entities, or click inside a closed contour (Ctrl+A: all), then right-click and click the start point.".into(),
            SketchTool::Xform(_) => "Click or box-select entities, or click inside a closed contour; set the values, then OK (or right-click).".into(),
            SketchTool::Mirror if s.ts.mirror_pick_axis => "Click the line to mirror about, or inside a closed contour to mirror it too; then OK (or right-click).".into(),
            SketchTool::Mirror => "Click or box-select the entities to mirror, or click inside a closed contour; then right-click.".into(),
            SketchTool::Slot => "Click the first center, the second center, then set the width.".into(),
            SketchTool::Spline => "Click points. Double-click, right-click or Esc to finish; click the first point to close the curve.".into(),
            SketchTool::Text => "Click to place the text, then type it in the PropertyManager.".into(),
            SketchTool::Convert => "Click model edges, or faces for all of their edges; then OK (Enter or right-click).".into(),
            SketchTool::Trim if cad.trim_mode == crate::state::TrimMode::Power => "Drag across the entities to trim, or click them.".into(),
            SketchTool::Trim => "Click a segment to trim it. The PropertyManager has the other ways to trim.".into(),
            SketchTool::Select => "Select entities to add relations or drag them. Double-click a dimension to modify it.".into(),
        };
    }
    if let Some(a) = cad.asm.as_ref().filter(|a| a.editing.is_none()) {
        let text = if a.busy() { "Set the options, then OK or Enter. Esc cancels." } else { "Drag components to move them, with the right button to rotate them, with Ctrl to copy them." };
        return text.into();
    }
    if cad.home {
        return "Create a new part (Ctrl+N) or open one (Ctrl+O).".into();
    }
    if crate::extra_ui::begins_at_edge(cad) {
        return "Miter Flange: click a straight edge of the sheet, near the end to draw the profile at.".into();
    }
    if let Some(pm) = &cad.pm {
        return format!("{}: set the parameters and click OK.", pm.cmd.title());
    }
    "Mendy CAD — middle-drag to rotate, Ctrl+middle-drag to pan, wheel to zoom.".into()
}

// ---------------------------------------------------------------------
// Left panel: FeatureManager / PropertyManager
// ---------------------------------------------------------------------

pub fn left_panel(ui: &mut egui::Ui, cad: &mut Cad) {
    // A sketch of an assembly: as wide as the assembly's own panel.
    let layout = crate::assembly::layout::active(cad);
    let (id, size) = if layout { ("asm_panel", 280.0) } else { ("leftpanel", 270.0) };
    egui::Panel::left(id).resizable(true).default_size(size).min_size(if layout { 210.0 } else { 200.0 }).frame(egui::Frame::new().fill(TREE_BG).inner_margin(egui::Margin::same(0)).stroke(Stroke::new(1.0, Color32::from_rgb(205, 208, 214)))).show(ui, |ui| crate::side::inside(ui, |ui| {
        let wanted = pm_wanted(cad);
        if !wanted {
            cad.left_tree = false;
        }
        let show_pm = wanted && !cad.left_tree;
        let display = !show_pm && cad.show_display && !cad.cfg.tab;
        let configs = !show_pm && cad.cfg.tab && !layout && !cad.in_assembly();
        // Manager tabs
        let w = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(vec2(w, 30.0), egui::Sense::hover());
        ui.painter().rect_filled(bar, 0.0, PANEL_BG);
        let tabs = [(if layout { Icon::Assembly } else { Icon::Part }, "FeatureManager Design Tree", !show_pm && !display && !configs), (Icon::Relations, "PropertyManager", show_pm), (Icon::Config, "ConfigurationManager", configs), (Icon::Appearance, "DisplayManager", display)];
        let shown = if layout || cad.in_assembly() { 3 } else { 4 };
        for (i, (icon, tip, on)) in tabs.into_iter().enumerate().filter(|(i, _)| *i != 2 || shown == 4) {
            let i = if i == 3 && shown == 3 { 2 } else { i };
            let which = if shown == 3 && i == 2 { 3 } else { i };
            let r = ERect::from_min_size(bar.min + vec2(6.0 + i as f32 * 38.0, 2.0), vec2(36.0, 28.0));
            let resp = ui.interact(r, egui::Id::new(("manager_tab", i)), egui::Sense::click()).on_hover_text(tip);
            if on {
                ui.painter().rect_filled(r, 0.0, Color32::WHITE);
                ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(2.5, ACCENT));
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 0.0, Color32::from_rgb(229, 241, 251));
            }
            paint(ui.painter(), ERect::from_center_size(r.center(), egui::Vec2::splat(18.0)), icon, i != 1 || wanted);
            if resp.clicked() && i != 1 {
                if cad.look_edit.is_none() || which == 3 {
                    cad.show_display = which == 3;
                }
                cad.cfg.tab = which == 2;
                cad.left_tree = wanted;
            } else if resp.clicked() && wanted {
                cad.left_tree = false;
            }
        }
        ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, Color32::from_rgb(205, 208, 214)));
        // The study below the features, as wide.
        if !show_pm && !display && !configs && !cad.in_assembly() && cad.sketch.is_none() && (matches!(cad.cm_tab, CmTab::Simulation | CmTab::Cam) || cad.sim.open.is_some()) {
            let h = ui.available_height();
            let cam = cad.cm_tab == CmTab::Cam;
            egui::Panel::bottom(if cam { "cam_tree" } else { "sim_tree" }).resizable(true).default_size(h * 0.55).size_range(60.0..=(h - 60.0).max(61.0)).frame(egui::Frame::new().fill(TREE_BG).stroke(Stroke::new(1.0, Color32::from_rgb(205, 208, 214)))).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt(if cam { "cam_scroll" } else { "sim_scroll" }).auto_shrink([false, false]).show(ui, |ui| if cam { crate::cam::tree(ui, cad) } else { crate::sim::tree(ui, cad) });
            });
        }
        if show_pm {
            scroll_beside(ui);
        }
        egui::ScrollArea::vertical().id_salt(if show_pm { "pm_scroll" } else if display { "display_scroll" } else if configs { "config_scroll" } else { "tree_scroll" }).auto_shrink([false, false]).show(ui, |ui| {
            if display {
                crate::looks_ui::panel(ui, cad);
            } else if configs {
                crate::config_ui::manager(ui, cad);
            } else if !show_pm {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(2.0);
                if crate::assembly::layout::active(cad) { crate::assembly::tree(ui, cad) } else { feature_tree(ui, cad) }
            } else if cad.pm.is_some() {
                property_manager(ui, cad);
            } else if crate::plugins::feature::open() {
                crate::plugins::feature::panel(ui, cad);
            } else if cad.sim.edit.is_some() {
                crate::sim::editor(ui, cad);
            } else if cad.cam.edit.is_some() {
                crate::cam::editor(ui, cad);
            } else {
                sketch_pm(ui, cad);
            }
        });
    }));
}

/// Is there something for the PropertyManager to show?
fn pm_wanted(cad: &Cad) -> bool {
    crate::plugins::feature::open() || cad.pm.is_some() || cad.sim.edit.is_some() || cad.cam.edit.is_some() || cad.sketch.as_ref().is_some_and(|s| s.tool != SketchTool::Select || cad.selection.iter().any(|x| matches!(x, Sel::SkEntity(_) | Sel::SkPoint(_) | Sel::SkConstraint(_))))
}

/// While the PropertyManager covers the tree, SolidWorks shows the tree as a
/// flyout over the graphics area.
fn flyout_tree(ctx: &egui::Context, vp: ERect, cad: &mut Cad) {
    if !pm_wanted(cad) || cad.left_tree {
        return;
    }
    let needed = cad.pm.as_ref().is_some_and(|p| matches!(p.focus, PmFocus::Features | PmFocus::Extra(_)));
    let layout = crate::assembly::layout::active(cad);
    egui::Area::new("flyout_tree".into()).fixed_pos(vp.left_top() + vec2(8.0, 8.0)).order(egui::Order::Middle).show(ctx, |ui| {
        ui.set_width(240.0);
        let open = cad.flyout_open || needed;
        let (rect, resp) = ui.allocate_exact_size(vec2(240.0, 22.0), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, 2.0, Color32::from_rgba_unmultiplied(229, 241, 251, 200));
        }
        triangle(ui.painter(), pos2(rect.left() + 8.0, rect.center().y), open);
        paint(ui.painter(), ERect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), egui::Vec2::splat(16.0)), if layout { Icon::Assembly } else { Icon::Part }, true);
        ui.painter().text(pos2(rect.left() + 40.0, rect.center().y), Align2::LEFT_CENTER, &cad.doc.name, FontId::proportional(12.5), Color32::from_rgb(20, 20, 20));
        if resp.clicked() {
            cad.flyout_open = !cad.flyout_open;
        }
        if open {
            egui::Frame::new().fill(Color32::from_rgba_unmultiplied(252, 252, 253, 235)).stroke(Stroke::new(1.0, Color32::from_rgb(205, 208, 214))).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("flyout_scroll").max_height((vp.height() - 120.0).max(80.0)).min_scrolled_height((vp.height() - 120.0).max(80.0)).show(ui, |ui| {
                    ui.set_width(236.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if layout { crate::assembly::tree(ui, cad) } else { feature_tree(ui, cad) }
                });
            });
        }
    });
}

pub fn tree_row(ui: &mut egui::Ui, icon: Icon, text: &str, indent: f32, selected: bool, hovered_ext: bool, dim: bool, error: bool) -> egui::Response {
    let h = 20.0;
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), egui::Sense::click_and_drag());
    crate::search::seen(ui, "row:", text, ERect::from_min_size(rect.min, vec2(rect.width().min(150.0), rect.height())));
    let painter = ui.painter_at(rect);
    if selected {
        painter.rect_filled(rect, 0.0, Color32::from_rgb(204, 228, 247));
    } else if resp.hovered() || hovered_ext {
        painter.rect_filled(rect, 0.0, Color32::from_rgb(232, 242, 252));
    }
    let ir = ERect::from_min_size(pos2(rect.left() + 6.0 + indent, rect.top() + 2.0), vec2(16.0, 16.0));
    paint(&painter, ir, icon, !dim);
    let col = if error {
        Color32::from_rgb(200, 0, 0)
    } else if dim {
        Color32::from_rgb(150, 150, 150)
    } else {
        Color32::from_rgb(20, 20, 20)
    };
    let label = if error { format!("{text}  (!)") } else { text.to_string() };
    // One line, ended with … where the tree is too narrow; the whole name
    // shows on hover then.
    let left = ir.right() + 6.0;
    let mut job = egui::text::LayoutJob::simple_singleline(label.clone(), FontId::proportional(13.0), col);
    job.wrap = egui::text::TextWrapping { max_width: (rect.right() - left - 4.0).max(8.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
    let elided = galley.elided;
    painter.galley(pos2(left, rect.center().y - galley.size().y / 2.0), galley, col);
    if elided { resp.on_hover_text(label) } else { resp }
}

fn extra_icon(k: mendy_document::extra::ExtraKind) -> Icon {
    use mendy_document::extra::ExtraKind as X;
    match k {
        X::Combine => Icon::Combine,
        X::DeleteBody => Icon::DeleteBody,
        X::Scale => Icon::Scale,
        X::Rib => Icon::Rib,
        X::Thread => Icon::Thread,
        X::SketchPattern | X::CurvePattern | X::VariablePattern => Icon::LinearPattern,
        X::TablePattern => Icon::Table,
        X::Cavity | X::Intersect => Icon::Combine,
        X::BoundaryBoss => Icon::Loft,
        X::BoundaryCut => Icon::LoftCut,
        X::CurveRefs | X::Composite => Icon::Curve,
        X::Axis => Icon::Axis,
        X::PlaneAngle | X::PlaneMid | X::PlaneNormal | X::PlaneThrough => Icon::Plane,
        X::Draft => Icon::Draft,
        X::SplitLine => Icon::SplitLine,
        X::ProjectedCurve => Icon::Curve,
        X::RefPoint => Icon::RefPoint,
        X::ConnectPoint => Icon::ConnectPoint,
        X::CoordSys => Icon::CoordSys,
        X::Member => Icon::Member,
        X::TrimExtend => Icon::TrimMember,
        X::Gusset | X::WeldBead => Icon::Gusset,
        X::EndCap => Icon::EndCap,
        X::Sketch3d => Icon::Sketch3d,
        X::MountingBoss => Icon::Boss,
        X::SnapHook => Icon::SnapHook,
        X::Vent => Icon::Vent,
        X::LipGroove => Icon::Lip,
        X::Curve => Icon::Curve,
        X::TaperHelix => Icon::Helix,
        X::FillPattern => Icon::FillPattern,
        X::Wrap => Icon::Wrap,
        X::Indent => Icon::Indent,
        X::Thicken => Icon::Thicken,
        X::SheetBase => Icon::SheetBase,
        X::EdgeFlange | X::Hem => Icon::EdgeFlange,
        X::InsertPart => Icon::Part,
        X::MirrorPart => Icon::Mirror,
        X::SketchedBend => Icon::SketchedBend,
        X::MiterFlange => Icon::MiterFlange,
        X::Jog => Icon::Jog,
        X::Form => Icon::Form,
        X::LoftedBend => Icon::LoftedBend,
        X::FlatPattern => Icon::Flatten,
        X::Flex => Icon::Flex,
        X::Deform => Icon::Deform,
        X::Surf(op) => {
            use mendy_document::extra::SurfOp as S;
            match op {
                S::Revolve => Icon::Revolve,
                S::Sweep => Icon::Sweep,
                S::Loft => Icon::Loft,
                S::Boundary => Icon::SurfBoundary,
                S::Fill => Icon::SurfFill,
                S::Planar => Icon::SurfPlanar,
                S::Offset | S::MidSurface => Icon::SurfOffset,
                S::Ruled | S::Radiate => Icon::SurfRuled,
                S::Knit => Icon::Knit,
                S::Extend => Icon::Extend,
                S::Trim => Icon::Trim,
                S::Untrim => Icon::SurfUntrim,
                S::ReplaceFace => Icon::ReplaceFace,
                S::CutWith => Icon::SurfCut,
                S::ThickenCut => Icon::Thicken,
                S::Freeform => Icon::Freeform,
            }
        }
        X::SurfaceExtrude => Icon::SurfExtrude,
        X::DeleteFace => Icon::DeleteFace,
        X::MoveFace => Icon::MoveFace,
        X::Dome => Icon::Dome,
        X::TabSlot => Icon::TabSlot,
        X::SweptFlange => Icon::SweptFlange,
        X::ClosedCorner => Icon::ClosedCorner,
        X::SheetGusset => Icon::SheetGusset,
        X::Unfold => Icon::Unfold,
        X::Fold => Icon::Fold,
        X::ConvertSheet => Icon::ConvertSheet,
        X::Stock | X::Imported => Icon::Part,
    }
}

pub fn feature_icon(k: &FeatureKind) -> Icon {
    match k {
        FeatureKind::Extra(e) => extra_icon(e.kind()),
        FeatureKind::Sketch { .. } => Icon::Sketch,
        FeatureKind::RefPlane { .. } => Icon::Plane,
        FeatureKind::Extrude { cut: false, .. } => Icon::Extrude,
        FeatureKind::Extrude { cut: true, .. } => Icon::Cut,
        FeatureKind::Revolve { cut: false, .. } => Icon::Revolve,
        FeatureKind::Revolve { cut: true, .. } => Icon::RevolveCut,
        FeatureKind::Fillet { .. } => Icon::Fillet,
        FeatureKind::Chamfer { .. } => Icon::Chamfer,
        FeatureKind::Shell { .. } => Icon::Shell,
        FeatureKind::Split { .. } => Icon::Split,
        FeatureKind::Helix { .. } => Icon::Helix,
        FeatureKind::Sweep { cut: false, .. } => Icon::Sweep,
        FeatureKind::Sweep { cut: true, .. } => Icon::SweepCut,
        FeatureKind::Loft { cut: false, .. } => Icon::Loft,
        FeatureKind::Loft { cut: true, .. } => Icon::LoftCut,
        FeatureKind::CopyBody { .. } => Icon::CopyBody,
        FeatureKind::Hole { .. } => Icon::Hole,
        FeatureKind::Mirror { .. } => Icon::Mirror,
        FeatureKind::LinearPattern { .. } => Icon::LinearPattern,
        FeatureKind::CircularPattern { .. } => Icon::CircularPattern,
    }
}

pub fn tree_click(cad: &mut Cad, s: Sel, additive: bool) {
    // In a sketch, a plane stands for the line where it crosses the sketch.
    if cad.sketch.is_some() {
        if let Some(p) = commands::sel_to_plane(cad, &s) {
            sketch_mode::pick_plane_reference(cad, p, additive);
            return;
        }
    }
    if cad.awaiting_sketch_plane {
        if let Some(p) = commands::sel_to_plane(cad, &s) {
            commands::plane_picked(cad, p);
            return;
        }
    }
    if cad.pm.is_some() {
        if !commands::pm_pick(cad, s) {
            cad.set_status("That item cannot be used for this selection box.");
        }
        return;
    }
    cad.toggle_select(s, additive);
}

/// A folder's row: click opens or closes it; it is renamed in place.
fn folder_row(ui: &mut egui::Ui, cad: &mut Cad, k: usize, act: &mut Option<(usize, &'static str)>) {
    let (name, closed) = (cad.doc.folders[k].name.clone(), cad.doc.folders[k].closed);
    if let Some((_, mut text)) = cad.folder_rename.clone().filter(|r| r.0 == k) {
        let resp = ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width() - 30.0));
        match rename_field(ui, &resp, &text, 7 << 40 | k as u64) {
            Some(true) => {
                if let Some(id) = cad.doc.folders[k].plugin {
                    if let Err(e) = crate::plugins::feature::rename(cad, id, &text) {
                        cad.set_status(e);
                    }
                } else if !text.trim().is_empty() && text.trim() != name {
                    cad.checkpoint();
                    cad.doc.folders[k].name = text.trim().to_string();
                }
                cad.folder_rename = None;
            }
            Some(false) => cad.folder_rename = None,
            None => cad.folder_rename = Some((k, text)),
        }
        return;
    }
    // What a plugin's feature made.
    if let Some(f) = cad.doc.folders[k].plugin.and_then(|id| cad.doc.plugin_features.iter().find(|f| f.id == id)).cloned() {
        let label = if f.suppressed { format!("{name} (suppressed)") } else { name };
        let r = crate::assembly::plugin_row(ui, &f, &label, 14.0, false, None);
        let tip = ERect::from_center_size(pos2(r.rect.left() + 11.0, r.rect.center().y), vec2(16.0, 20.0));
        triangle(ui.painter(), tip.center(), !closed);
        if r.double_clicked() {
            crate::plugins::feature::ask_edit(f.id);
        } else if r.clicked() && r.interact_pointer_pos().is_some_and(|p| tip.contains(p)) {
            *act = Some((k, "toggle"));
        } else if r.clicked() {
            // Its features are what is lit.
            cad.selection = cad.doc.folders[k].features.iter().map(|x| Sel::Feature(*x)).collect();
        }
        r.context_menu(|ui| {
            match crate::assembly::plugin_menu(ui, &f) {
                Some("edit") => crate::plugins::feature::ask_edit(f.id),
                Some(w) => *act = Some((k, w)),
                None => {}
            }
            if crate::icons::menu_item(ui, "Dissolve into Features").on_hover_text("Its features stay, as ones you made yourself: the plugin no longer changes them.").clicked() {
                *act = Some((k, "dissolve"));
                ui.close();
            }
        });
        return;
    }
    let r = tree_row(ui, Icon::Folder, &name, 14.0, false, false, false, false);
    triangle(ui.painter(), pos2(r.rect.left() + 11.0, r.rect.center().y), !closed);
    if r.clicked() {
        *act = Some((k, "toggle"));
    }
    r.context_menu(|ui| {
        if crate::icons::menu_item(ui, "Rename Folder").clicked() {
            *act = Some((k, "rename"));
            ui.close();
        }
        if crate::icons::menu_item(ui, "Delete Folder (keeps its features)").clicked() {
            *act = Some((k, "dissolve"));
            ui.close();
        }
    });
}

/// The root of a tree: a double-click, or Rename on its menu, renames the
/// document (and its file, when it has one). The name typed, once done.
pub fn root_row(ui: &mut egui::Ui, cad: &mut Cad, icon: Icon, label: &str, name: &str, bad: bool) -> Option<String> {
    if let Some(mut text) = cad.root_rename.clone() {
        let resp = ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width() - 8.0))
        });
        match rename_field(ui, &resp.inner, &text, 9 << 40) {
            Some(true) => {
                cad.root_rename = None;
                return Some(text);
            }
            Some(false) => cad.root_rename = None,
            None => cad.root_rename = Some(text),
        }
        return None;
    }
    let r = tree_row(ui, icon, label, 0.0, false, false, false, bad);
    if r.double_clicked() {
        cad.root_rename = Some(name.to_string());
    }
    let saved = cad.path.is_some() && !crate::platform::WEB;
    r.on_hover_text(if saved { "Double-click to rename it, and its file." } else { "Double-click to rename it." }).context_menu(|ui| {
        if crate::icons::menu_item(ui, "Rename Document").clicked() {
            cad.root_rename = Some(name.to_string());
            ui.close();
        }
    });
    None
}

fn feature_tree(ui: &mut egui::Ui, cad: &mut Cad) {
    let additive = ui.input(|i| i.modifiers.command || i.modifiers.shift);
    let mut hover: Option<Sel> = None;
    let name = cad.doc.name.clone();
    let config = cad.doc.config_name().to_string();
    if let Some(n) = root_row(ui, cad, Icon::Part, &format!("{name}  ({config}<<{config}>_Display State 1>)"), &name, false) {
        commands::rename_document(cad, &n);
    }
    let mut action: Option<(FeatureId, &'static str)> = None;
    crate::history::folder(ui, cad, additive, &mut hover, &mut action);
    crate::dim_tags::row(ui, cad);
    let material = cad.doc.material.clone();
    let r = tree_row(ui, Icon::Material, &format!("Material <{}>", material.as_deref().unwrap_or("not specified")), 14.0, false, false, material.is_none(), false);
    r.context_menu(|ui| crate::evaluate::material_menu(ui, cad));
    if !cad.out.bodies.is_empty() {
        body_folder(ui, cad, additive, &mut hover, false);
        body_folder(ui, cad, additive, &mut hover, true);
        crate::weld_ui::tree(ui, cad);
    }
    for p in [StdPlane::Front, StdPlane::Top, StdPlane::Right] {
        let s = Sel::Plane(p);
        let r = tree_row(ui, Icon::Plane, p.name(), 14.0, cad.is_selected(s), cad.hover == Some(s), false, false);
        if r.hovered() {
            hover = Some(s);
        }
        if r.clicked() {
            tree_click(cad, s, additive);
        }
        r.context_menu(|ui| {
            if crate::icons::menu_item(ui, "Sketch").clicked() {
                commands::start_sketch(cad, PlaneRef::Std(p), AfterSketch::None);
                ui.close();
            }
            if crate::icons::menu_item(ui, "Normal To").clicked() {
                cad.view_requests.push(ViewRequest::NormalToggle(p.frame()));
                ui.close();
            }
        });
    }
    let r = tree_row(ui, Icon::Origin, "Origin", 14.0, cad.is_selected(Sel::Origin), false, !crate::prefs::get().origin, false);
    if r.clicked() {
        tree_click(cad, Sel::Origin, additive);
    }
    r.context_menu(crate::prefs::origin_menu);

    // Features. Sketches consumed by a later feature are shown as children.
    let active = cad.doc.active_len();
    let n = cad.doc.features.len();
    let mut rows: Vec<(usize, Option<usize>)> = vec![]; // (feature index, parent index)
    for (i, f) in cad.doc.features.iter().enumerate() {
        // (What the AI made comes into the tree when it is shown.)
        if cad.ai.unseen.contains(&f.id) {
            continue;
        }
        if matches!(f.kind, FeatureKind::Sketch { .. }) || f.kind.is_curve() {
            if cad.doc.consumer_of(f.id).is_some_and(|c| !cad.ai.unseen.contains(&c)) {
                continue;
            }
        }
        rows.push((i, None));
        for sid in f.kind.inputs() {
            let Some(si) = cad.doc.index_of(sid) else { continue };
            rows.push((si, Some(i)));
            // A helix under its sweep brings its own sketch along.
            for inner in cad.doc.features[si].kind.inputs() {
                if let Some(k) = cad.doc.index_of(inner) {
                    rows.push((k, Some(i)));
                }
            }
        }
    }
    let mut row_rects: Vec<(usize, ERect)> = vec![];
    let mut drop_rows: Vec<(usize, ERect)> = vec![];
    let mut rollback_drawn = false;
    let mut bar: Option<egui::Response> = None;
    // Folders (Add to New Folder): a row before their first feature, the
    // features under it, hidden while it is closed.
    if (!cad.doc.folders.is_empty() || !cad.doc.plugin_features.is_empty()) && !crate::plugins::feature::open() {
        cad.doc.tidy_folders();
    }
    let top_rows: Vec<FeatureId> = rows.iter().filter(|r| r.1.is_none()).map(|r| cad.doc.features[r.0].id).collect();
    let mut folders_drawn: Vec<usize> = vec![];
    let mut folder_act: Option<(usize, &'static str)> = None;
    for (i, parent) in rows {
        let is_top = parent.is_none();
        if is_top && i >= active && !rollback_drawn {
            bar = Some(rollback_bar(ui, &mut rollback_drawn));
        }
        let owner = cad.doc.features[parent.unwrap_or(i)].id;
        let folder = cad.doc.folder_of(owner);
        if let (Some(k), true) = (folder, is_top) {
            if !folders_drawn.contains(&k) {
                folders_drawn.push(k);
                let top = ui.cursor().top();
                folder_row(ui, cad, k, &mut folder_act);
                // (Closed: what is dragged can go above it.)
                if cad.doc.folders[k].closed {
                    drop_rows.push((i, ERect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.min_rect().bottom())));
                }
            }
        }
        if folder.is_some_and(|k| cad.doc.folders[k].closed) {
            continue;
        }
        let deeper = if folder.is_some() { 16.0 } else { 0.0 };
        let f = cad.doc.features[i].clone();
        let sel = Sel::Feature(f.id);
        let rolled = i >= active && parent.is_none_or(|p| p >= active);
        let err = cad.out.errors.get(&f.id).map(|e| format!("Rebuild error: {e}")).or_else(|| {
            let mine: Vec<&String> = cad.eq_errors.iter().filter(|e| cad.doc.equation_error_feature(e) == Some(f.id)).collect();
            (!mine.is_empty()).then(|| format!("Equation error: {}", mine.iter().map(|e| e.as_str()).collect::<Vec<_>>().join("\n")))
        });
        let name = if f.suppressed { format!("{} (suppressed)", f.name) } else { f.name.clone() };
        let name = match definition(cad, f.id) {
            Some(mark) => format!("{mark} {name}"),
            None => name,
        };
        let editing = cad.sketch.as_ref().is_some_and(|s| s.feature == f.id);
        let label = if editing { format!("{name}  (editing)") } else { name };
        if cad.rename.as_ref().is_some_and(|r| r.0 == f.id) {
            let (_, mut text) = cad.rename.clone().unwrap();
            let resp = ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width() - 30.0));
            match rename_field(ui, &resp, &text, u64::from(f.id.0) | 1 << 40) {
                Some(true) => {
                    if !text.trim().is_empty() && text.trim() != f.name {
                        cad.checkpoint();
                        cad.doc.rename_feature(f.id, text.trim());
                    }
                    cad.rename = None;
                }
                Some(false) => cad.rename = None,
                None => cad.rename = Some((f.id, text)),
            }
            continue;
        }
        let hideable = can_hide(cad, f.id);
        // The feature of the face or edge picked is lit as well.
        // A sketch line picked or pointed at on the model lights its sketch.
        let line_of = |s: &Sel| matches!(s, Sel::SketchLine(id, _) if *id == f.id);
        let traced = cad.traced == Some(f.id) || cad.selection.iter().any(line_of);
        let hovered = cad.hover == Some(sel) || cad.hover.as_ref().is_some_and(line_of);
        let r = tree_row(ui, feature_icon(&f.kind), &label, if is_top { 14.0 } else { 30.0 } + deeper, cad.is_selected(sel) || traced, hovered, rolled || f.suppressed || (hideable && !cad.doc.visible(f.id)), err.is_some());
        if traced && cad.trace_seen != cad.traced_for {
            r.scroll_to_me(None);
            cad.trace_seen = cad.traced_for;
        }
        if cad.tree_goto == Some(f.id) {
            r.scroll_to_me(Some(egui::Align::Center));
            cad.tree_goto = None;
        }
        if is_top {
            row_rects.push((i, r.rect));
            drop_rows.push((i, r.rect));
        }
        if r.drag_started_by(egui::PointerButton::Primary) && can_reorder(ui, cad, sel) {
            ui.data_mut(|d| d.insert_temp(dragged_row(), f.id));
        }
        let r = if let Some(e) = &err { r.on_hover_text(e.as_str()) } else { r };
        if r.hovered() {
            hover = Some(sel);
        }
        if r.clicked() {
            tree_click(cad, sel, additive);
        }
        if r.double_clicked() {
            action = Some((f.id, "edit"));
        }
        let is_sketch = matches!(f.kind, FeatureKind::Sketch { .. });
        r.context_menu(|ui| {
            comment_item(ui, cad, Sel::Feature(f.id));
            let is_plane = f.kind.is_plane();
            if is_plane && cad.pm.is_none() && cad.sketch.is_none() && crate::icons::menu_item(ui, "Sketch").clicked() {
                action = Some((f.id, "sketch_on"));
                ui.close();
            }
            if let Some(fr) = cad.out.frames.get(&f.id).copied() {
                if crate::icons::menu_item(ui, "Normal To").clicked() {
                    cad.view_requests.push(ViewRequest::NormalToggle(fr));
                    ui.close();
                }
            }
            if hideable && crate::icons::menu_item(ui, if cad.doc.visible(f.id) { "Hide" } else { "Show" }).clicked() {
                action = Some((f.id, "show_hide"));
                ui.close();
            }
            ui.separator();
            if is_sketch {
                if crate::icons::menu_item(ui, "Edit Sketch").clicked() {
                    action = Some((f.id, "edit_sketch"));
                    ui.close();
                }
                if crate::icons::menu_item(ui, "Edit Sketch Plane").clicked() {
                    action = Some((f.id, "replane"));
                    ui.close();
                }
                let linked = cad.doc.sketch(f.id).is_some_and(|s| s.live_entities().any(|(_, e)| e.converted.is_some() || e.plane.is_some()));
                if linked && crate::icons::menu_item(ui, "Break External Links").on_hover_text("Converted entities and references become the sketch's own geometry, where they are now: no longer On Edge, they do not follow the model.").clicked() {
                    action = Some((f.id, "unlink"));
                    ui.close();
                }
            } else {
                if crate::icons::menu_item(ui, "Edit Feature").clicked() {
                    action = Some((f.id, "edit"));
                    ui.close();
                }
                if crate::bodies::source_of(cad, f.id).is_some() && crate::icons::menu_item(ui, "Open Source Part").clicked() {
                    action = Some((f.id, "source"));
                    ui.close();
                }
                if let Some(s) = f.kind.sketch_input() {
                    if crate::icons::menu_item(ui, "Edit Sketch").clicked() {
                        action = Some((s, "edit_sketch"));
                        ui.close();
                    }
                }
            }
            ui.separator();
            if crate::icons::menu_item(ui, if f.suppressed { "Unsuppress" } else { "Suppress" }).clicked() {
                action = Some((f.id, "suppress"));
                ui.close();
            }
            let configured = cad.doc.configured(&mendy_document::config::Item::Suppress(f.id)).is_some();
            if crate::icons::menu_item(ui, if configured { "Configure Feature (in the Design Table)" } else { "Configure Feature" }).clicked() {
                action = Some((f.id, "configure"));
                ui.close();
            }
            if is_top && crate::icons::menu_item(ui, "Roll Back").clicked() {
                action = Some((f.id, "rollback"));
                ui.close();
            }
            if cad.doc.rollback.is_some() && crate::icons::menu_item(ui, "Roll to End").clicked() {
                action = Some((f.id, "roll_end"));
                ui.close();
            }
            if crate::icons::menu_item(ui, "Rename (F2)").clicked() {
                action = Some((f.id, "rename"));
                ui.close();
            }
            if is_top && crate::icons::menu_item(ui, "Add to New Folder").clicked() {
                action = Some((f.id, "folder"));
                ui.close();
            }
            ui.separator();
            if crate::icons::menu_item(ui, "Delete...").clicked() {
                action = Some((f.id, "delete"));
                ui.close();
            }
        });
    }
    if !rollback_drawn {
        bar = Some(rollback_bar(ui, &mut rollback_drawn));
    }
    if let Some(b) = bar {
        rollback_drop(ui, cad, &b, &row_rects);
    }
    let _ = n;
    reorder_drop(ui, cad, &drop_rows, &top_rows);
    match folder_act {
        Some((k, "toggle")) => {
            if let Some(f) = cad.doc.folders.get_mut(k) {
                f.closed = !f.closed;
            }
        }
        Some((k, "rename")) => cad.folder_rename = cad.doc.folders.get(k).map(|f| (k, f.name.clone())),
        Some((k, "dissolve")) => {
            cad.checkpoint();
            if k < cad.doc.folders.len() {
                cad.doc.folders.remove(k);
                cad.doc.tidy_folders();
            }
        }
        Some((k, what)) => {
            if let Some(id) = cad.doc.folders.get(k).and_then(|f| f.plugin) {
                match what {
                    "suppress" => crate::plugins::feature::suppress(cad, id),
                    "delete" => crate::plugins::feature::delete(cad, id),
                    _ => {}
                }
            }
        }
        _ => {}
    }
    if let Some((id, "folder")) = action {
        action = None;
        // The features selected in the tree, with the one clicked: they must
        // follow one another, as in SolidWorks.
        let mut ids: Vec<FeatureId> = cad.selection.iter().filter_map(|s| if let Sel::Feature(x) = s { Some(*x) } else { None }).filter(|x| top_rows.contains(x)).collect();
        if !ids.contains(&id) {
            ids = vec![id];
        }
        let mut at: Vec<usize> = ids.iter().filter_map(|x| top_rows.iter().position(|y| y == x)).collect();
        at.sort_unstable();
        if at.windows(2).all(|w| w[1] == w[0] + 1) {
            cad.checkpoint();
            let k = cad.doc.add_folder(&ids);
            cad.folder_rename = Some((k, cad.doc.folders[k].name.clone()));
        } else {
            cad.set_status("Add to New Folder: select features that follow one another in the tree.");
        }
    }
    ui.allocate_space(vec2(1.0, 40.0));
    if crate::shortcuts::hit_ui(ui.ctx(), crate::shortcuts::Do::Rename) {
        match cad.selection.first().copied() {
            Some(Sel::Feature(id)) => action = Some((id, "rename")),
            Some(Sel::Body(b)) if cad.out.labels.is_empty() => {
                cad.body_rename = Some((b, cad.body_name(b)));
                cad.bodies_open = true;
            }
            _ => {}
        }
    }

    if let Some((id, what)) = action {
        match what {
            "edit" => commands::edit_feature(cad, id),
            "edit_sketch" => commands::edit_sketch(cad, id),
            "source" => {
                if let Some(p) = crate::bodies::source_of(cad, id) {
                    crate::bodies::open_source(cad, p);
                }
            }
            "sketch_on" => commands::start_sketch(cad, PlaneRef::Feature(id), AfterSketch::None),
            "suppress" => {
                cad.checkpoint();
                // A manual choice replaces the equation.
                cad.doc.set_suppress_link(id, "");
                if let Some(f) = cad.doc.get_mut(id) {
                    f.suppressed = !f.suppressed;
                }
                cad.needs_rebuild = true;
            }
            "configure" => crate::config_ui::configure(cad, mendy_document::config::Item::Suppress(id)),
            "show_hide" => show_hide(cad, id),
            "replane" => commands::start_replane(cad, id),
            "unlink" => commands::break_links(cad, id),
            "rollback" => {
                cad.doc.rollback = cad.doc.index_of(id);
                cad.needs_rebuild = true;
            }
            "roll_end" => {
                cad.doc.rollback = None;
                cad.needs_rebuild = true;
            }
            "rename" => {
                cad.rename = Some((id, cad.feature_name(id)));
            }
            "delete" => {
                // The row clicked, with the others selected if it is one of them.
                let mut ids: Vec<FeatureId> = cad.selection.iter().filter_map(|s| if let Sel::Feature(f) = s { Some(*f) } else { None }).collect();
                if !ids.contains(&id) {
                    ids = vec![id];
                }
                commands::ask_delete(cad, ids);
            }
            _ => {}
        }
    }
    if hover.is_none() && matches!(cad.hover, Some(Sel::Body(_))) {
        cad.hover = None;
    }
    // Told to the input routing, which lets go of a row pointed at before.
    if hover.is_some() {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("tree_hover"), true));
    }
    if let Some(h) = hover {
        cad.hover = Some(h);
    } else if matches!(cad.hover, Some(Sel::Feature(_)) | Some(Sel::Plane(_))) && !ui.ui_contains_pointer() {
        // keep viewport-driven hover
    }
}

/// What the tree shows before a sketch's name: (-) under defined, (+) over
/// defined, (?) not solved; nothing when fully defined. A sketch not solved
/// since it was opened is solved once, in a copy, for its report only: its
/// points stay where they were saved.
pub fn definition(cad: &mut Cad, id: FeatureId) -> Option<&'static str> {
    let sk = cad.doc.sketch(id)?;
    if sk.report.point_defined.is_empty() {
        let mut copy = sk.clone();
        copy.solve();
        let report = copy.report;
        if let Some(s) = cad.doc.sketch_mut(id) {
            s.report = report;
        }
    }
    let r = &cad.doc.sketch(id)?.report;
    match r.state {
        DefinitionState::OverDefined => Some("(+)"),
        _ if !r.converged => Some("(?)"),
        DefinitionState::UnderDefined => Some("(-)"),
        DefinitionState::FullyDefined => None,
    }
}

/// Sketches, curves, planes and axes can be hidden and shown.
fn can_hide(cad: &Cad, id: FeatureId) -> bool {
    use mendy_document::extra::Extra;
    cad.doc.get(id).is_some_and(|f| f.kind.is_plane() || f.kind.is_curve() || matches!(f.kind, FeatureKind::Sketch { .. } | FeatureKind::Extra(Extra::Axis { .. })))
}

fn show_hide(cad: &mut Cad, id: FeatureId) {
    cad.checkpoint();
    let on = !cad.doc.visible(id);
    // Several selected: the command applies to all of them.
    let mut ids: Vec<FeatureId> = cad.selection.iter().filter_map(|s| if let Sel::Feature(f) = s { Some(*f) } else { None }).filter(|f| can_hide(cad, *f)).collect();
    if !ids.contains(&id) {
        ids = vec![id];
    }
    for f in ids {
        cad.doc.set_visible(f, on);
    }
    cad.selection.clear();
    cad.hover = None;
    commands::offer_sketches(cad);
}

/// Solid Bodies / Surface Bodies folder: expands to the list of bodies.
fn body_folder(ui: &mut egui::Ui, cad: &mut Cad, additive: bool, hover: &mut Option<Sel>, surface: bool) {
    // What the AI has made, but not shown yet, is not here either.
    if let Some(was) = &cad.ai.bodies {
        let list: Vec<&String> = was.iter().filter(|b| b.1 == surface).map(|b| &b.0).collect();
        if !list.is_empty() {
            let row = tree_row(ui, Icon::Folder, &format!("{}({})", if surface { "Surface Bodies" } else { "Solid Bodies" }, list.len()), 14.0, false, false, false, false);
            triangle(ui.painter(), pos2(row.rect.left() + 11.0, row.rect.center().y), cad.bodies_open);
            for n in list.into_iter().filter(|_| cad.bodies_open) {
                tree_row(ui, Icon::Body, n, 30.0, false, false, false, false);
            }
        }
        return;
    }
    let list: Vec<usize> = (0..cad.out.bodies.len()).filter(|i| cad.out.bodies[*i].surface == surface).collect();
    if list.is_empty() {
        return;
    }
    let row = tree_row(ui, Icon::Folder, &format!("{}({})", if surface { "Surface Bodies" } else { "Solid Bodies" }, list.len()), 14.0, false, false, false, false);
    let hidden = cad.hidden.clone();
    let was = move |i: usize| hidden.get(i).copied().unwrap_or(false);
    // Expand / collapse triangle
    let c = pos2(row.rect.left() + 11.0, row.rect.center().y);
    triangle(ui.painter(), c, cad.bodies_open);
    if row.clicked() {
        cad.bodies_open = !cad.bodies_open;
    }
    row.context_menu(|ui| {
        if crate::icons::menu_item(ui, "Show All").clicked() {
            cad.set_hidden(|i| was(i) && !list.contains(&i));
            ui.close();
        }
        if crate::icons::menu_item(ui, "Hide All").clicked() {
            cad.set_hidden(|i| was(i) || list.contains(&i));
            ui.close();
        }
        if !surface {
            ui.separator();
            if crate::icons::menu_item(ui, "Save Bodies...").clicked() {
                crate::bodies::start(cad, None);
                ui.close();
            }
        }
    });
    if !cad.bodies_open {
        return;
    }
    for i in list {
        let sel = Sel::Body(i);
        let hidden = cad.body_hidden(i);
        let label = cad.body_name(i);
        // A body is lit up when one of its faces or edges is under the cursor.
        let lit = match cad.hover {
            Some(Sel::Body(b)) => b == i,
            Some(Sel::Face(f)) => cad.out.faces.get(f).is_some_and(|f| f.solid == i),
            Some(Sel::Edge(e)) => cad.out.edges.get(e).is_some_and(|e| e.solid == i),
            _ => false,
        };
        if cad.body_rename.as_ref().is_some_and(|r| r.0 == i) {
            let (_, mut text) = cad.body_rename.clone().unwrap();
            let resp = ui.horizontal(|ui| {
                ui.add_space(30.0);
                ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width() - 8.0))
            });
            let resp = resp.inner;
            match rename_field(ui, &resp, &text, i as u64) {
                Some(true) => {
                    cad.rename_body(i, &text);
                    cad.body_rename = None;
                }
                Some(false) => cad.body_rename = None,
                None => cad.body_rename = Some((i, text)),
            }
            continue;
        }
        let r = tree_row(ui, Icon::Body, &label, 30.0, cad.is_selected(sel), lit, hidden, false);
        if r.hovered() {
            *hover = Some(sel);
        }

        if r.clicked() {
            tree_click(cad, sel, additive);
        }
        r.context_menu(|ui| {
            comment_item(ui, cad, sel);
            body_menu(ui, cad, i);
        });
    }
}

/// Is there an AI to comment for? Only once its key is set up.
pub fn can_comment() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return crate::ai::chat().settings().ready();
    #[cfg(target_arch = "wasm32")]
    false
}

/// In the menus of the trees.
pub fn comment_item(ui: &mut egui::Ui, cad: &mut Cad, s: Sel) {
    if can_comment() && ui.button("Add Comment for AI...").clicked() {
        let p = ui.ctx().pointer_latest_pos().unwrap_or_default();
        begin_comment(cad, s, p);
        ui.close();
    }
}

pub fn begin_comment(cad: &mut Cad, s: Sel, p: egui::Pos2) {
    // The place is that of the thing itself.
    #[cfg(not(target_arch = "wasm32"))]
    crate::ai::attach::start_on(cad, s, Vec2::new(p.x, p.y));
    #[cfg(target_arch = "wasm32")]
    let _ = (cad, s, p);
}

/// The solid bodies selected, or with a face or edge selected.
pub fn selected_solids(cad: &Cad) -> Vec<usize> {
    let mut v: Vec<usize> = cad.selection.iter().filter_map(|s| cad.body_of(s)).filter(|b| cad.out.bodies.get(*b).is_some_and(|x| !x.surface)).collect();
    v.sort();
    v.dedup();
    v
}

/// 3D Printing in a menu. A part of several bodies (an assembly) asks what
/// is printed: the whole part, or only `bodies` (their components). True
/// once chosen.
fn print_items(ui: &mut egui::Ui, cad: &mut Cad, bodies: &[usize]) -> bool {
    if cad.in_assembly() {
        // The components of what is picked: in the tree, or faces and
        // bodies in the model.
        let mut picked = crate::print::sources_of(cad, bodies);
        let comps: Vec<u32> = cad.asm.as_ref().map_or(vec![], |a| cad.selection.iter().filter_map(|s| a.comp_of(s)).collect());
        for c in comps {
            if !picked.contains(&crate::print::Source::Component(c)) {
                picked.push(crate::print::Source::Component(c));
            }
        }
        return print_assembly_items(ui, cad, picked);
    }
    let several = cad.out.bodies.iter().filter(|b| !b.surface).count() > 1;
    if !several {
        let r = crate::icons::menu_item(ui, "3D Printing").on_hover_text("Opens it in the slicer you choose: Bambu Studio, OrcaSlicer, Prusa EasyPrint or another.").clicked();
        if r {
            let s = crate::print::sources_of(cad, bodies);
            crate::print::request(cad, s);
        }
        return r;
    }
    let icon = Some(crate::icons::Icon::Printer);
    if crate::icons::menu_row(ui, icon, true, "3D Printing: Whole Part").on_hover_text("All the bodies together, placed as they are in the model.").clicked() {
        crate::print::request(cad, vec![crate::print::Source::Part]);
        return true;
    }
    let label = if bodies.len() > 1 { format!("3D Printing: Selected Bodies ({})", bodies.len()) } else { "3D Printing: Selected Body".into() };
    let tip = if bodies.is_empty() { "Select a body first." } else { "Only what is selected, the bodies as they are in the model to each other." };
    if crate::icons::menu_row(ui, icon, !bodies.is_empty(), &label).on_hover_text(tip).clicked() {
        let s = crate::print::sources_of(cad, bodies);
        crate::print::request(cad, s);
        return true;
    }
    false
}

/// 3D Printing in an assembly's menu: the whole assembly (its hardware
/// left out), or the components `picked`, together as they are placed.
/// True once chosen.
pub fn print_assembly_items(ui: &mut egui::Ui, cad: &mut Cad, picked: Vec<crate::print::Source>) -> bool {
    let icon = Some(crate::icons::Icon::Printer);
    if crate::icons::menu_row(ui, icon, true, "3D Printing: Whole Assembly").on_hover_text("All the components together, placed as they are in the assembly; screws, nuts and other hardware are left out.").clicked() {
        crate::print::request(cad, vec![crate::print::Source::Part]);
        return true;
    }
    let label = if picked.len() > 1 { format!("3D Printing: Selected Components ({})", picked.len()) } else { "3D Printing: Selected Component".into() };
    let tip = if picked.is_empty() { "Select a component first." } else { "Only what is selected, together as placed in the assembly." };
    if crate::icons::menu_row(ui, icon, !picked.is_empty(), &label).on_hover_text(tip).clicked() {
        crate::print::request(cad, picked);
        return true;
    }
    false
}

/// Post Process ▸ 3D Printing (CNC to come) for some bodies. A submenu in
/// a menu and in the viewport's right-click popup alike. True once chosen.
pub fn post_process_menu(ui: &mut egui::Ui, cad: &mut Cad, bodies: &[usize]) -> bool {
    // Not in the browser: File > Export > 3MF is there for a slicer.
    if crate::platform::WEB {
        return false;
    }
    let mut chosen = false;
    post_process_submenu(ui, |ui| {
        if print_items(ui, cad, bodies) {
            chosen = true;
            ui.close();
        }
        chosen |= crate::plugins::menu_items(ui, true);
    });
    chosen
}

/// Whether a layer under the mouse is the user interface rather than the
/// viewport: any but the background, and the panels and buttons kept in it
/// (a click on the green check is not one on the model behind it).
pub fn is_ui_layer(l: egui::LayerId) -> bool {
    l.order != egui::Order::Background || [crate::side::ID, "confirm", "asm_confirm", "headsup", "exit_isolate"].iter().any(|id| l.id == egui::Id::new(*id))
}

/// File ▸ Export: every format the model can be written as.
pub fn export_menu(ui: &mut egui::Ui, cad: &mut Cad, kernel: &KernelRes) {
    use crate::icons::{Badge, menu_row, submenu};
    let part = !cad.in_assembly();
    submenu(ui, Icon::Badged(&Icon::Save, Badge::Send), "Export", |ui| {
        let row = |ui: &mut egui::Ui, icon: Icon, text: &str, tip: &str| {
            let r = menu_row(ui, Some(icon), true, text);
            let hit = if tip.is_empty() { r.clicked() } else { r.on_hover_text(tip).clicked() };
            if hit {
                ui.close();
            }
            hit
        };
        if row(ui, Icon::Part, "STEP...", "Exact solids, for other CAD programs.") {
            commands::export(cad, kernel, true);
        }
        ui.separator();
        if row(ui, Icon::Body, "STL...", "") {
            commands::export(cad, kernel, false);
        }
        if row(ui, Icon::Badged(&Icon::Body, Badge::Pattern), "STL per Body...", "A file for each body.") {
            commands::export_bodies(cad, kernel);
        }
        if row(ui, Icon::Render, "GLB (web pages)...", "The model with its colors and appearances, for web pages, viewers and rendering programs. What is hidden is left out.") {
            commands::export_as(cad, kernel, commands::Format::Glb);
        }
        if !part {
            return;
        }
        if row(ui, Icon::Printer, "3MF (3D printing)...", "") {
            commands::export_as(cad, kernel, commands::Format::ThreeMf);
        }
        if row(ui, Icon::Appearance, "OBJ...", "") {
            commands::export_as(cad, kernel, commands::Format::Obj);
        }
        ui.separator();
        if row(ui, Icon::Member, "IFC (Revit, BIM)...", "IFC 4 for Revit, ArchiCAD and other BIM programs: each body a Generic Model with its color and material. In Revit: Open > IFC, or Insert > Link IFC.") {
            commands::export_as(cad, kernel, commands::Format::Ifc);
        }
        if row(ui, Icon::Flatten, "Flat Pattern DXF...", "The sheet metal part unfolded.") {
            commands::export_flat(cad, kernel);
        }
        crate::plugins::formats::export_items(ui, cad);
    });
}

/// "Post Process ▸" drawn like the other rows of a menu, with its arrow,
/// in an egui menu and in the viewport's right-click popup alike.
pub fn post_process_submenu(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    popup_submenu(ui, Icon::Printer, "Post Process", add);
}

/// Export ▸ for some bodies of the part: these alone go into the file. True
/// once chosen.
pub fn export_bodies_menu(ui: &mut egui::Ui, cad: &mut Cad, bodies: &[usize]) -> bool {
    use crate::icons::{Badge, menu_row};
    use commands::Format;
    let title = if bodies.len() > 1 { format!("Export Selected Bodies ({})", bodies.len()) } else { "Export Selected Body".into() };
    let mut chosen = None;
    popup_submenu(ui, Icon::Badged(&Icon::Save, Badge::Send), &title, |ui| {
        for (icon, text, tip, format) in [
            (Icon::Part, "STEP...", "Exact solids, for other CAD programs.", Format::Step),
            (Icon::Body, "STL...", "For 3D printing and other programs.", Format::Stl),
            (Icon::Printer, "3MF (3D printing)...", "", Format::ThreeMf),
            (Icon::Appearance, "OBJ...", "", Format::Obj),
            (Icon::Render, "GLB (web pages)...", "With its colors and appearances, for web pages, viewers and rendering programs.", Format::Glb),
            (Icon::Member, "IFC (Revit, BIM)...", "IFC 4 for Revit, ArchiCAD and other BIM programs.", Format::Ifc),
        ] {
            let r = menu_row(ui, Some(icon), true, text);
            if (if tip.is_empty() { r } else { r.on_hover_text(tip) }).clicked() {
                chosen = Some(format);
                ui.close();
            }
        }
    });
    let Some(format) = chosen else { return false };
    cad.export_req = Some((format, bodies.to_vec()));
    true
}

/// A submenu in an egui menu and in the viewport's right-click popup alike.
pub fn popup_submenu(ui: &mut egui::Ui, picture: Icon, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    use egui::containers::menu::{SubMenuButton, is_in_menu};
    if is_in_menu(ui) {
        crate::icons::submenu(ui, picture, label, add);
        return;
    }
    let wide = ui.min_rect().width().max(150.0);
    let icon = |ui: &egui::Ui, r: ERect| crate::icons::paint(ui.painter(), ERect::from_center_size(pos2(r.left() + 13.0, r.center().y), vec2(16.0, 16.0)), picture, true);
    // A popup of our own (not an egui menu): the submenu opens on hover and
    // stays while the mouse goes over to it.
    let id = ui.id().with(("popup_submenu", label));
    let (rect, resp) = ui.allocate_exact_size(vec2(wide, 22.0), egui::Sense::click());
    let last: Option<ERect> = ui.data(|d| d.get_temp(id));
    let ptr = ui.ctx().pointer_hover_pos();
    let bridge = last.map(|l| ERect::from_min_max(rect.min, pos2(l.left() + 2.0, rect.max.y)));
    let open = resp.hovered() || ptr.is_some_and(|p| last.is_some_and(|l| l.contains(p)) || bridge.is_some_and(|b| b.contains(p)));
    let vis = ui.visuals().clone();
    if open {
        ui.painter().rect_filled(rect, 3.0, vis.widgets.hovered.weak_bg_fill);
    }
    let ink = vis.widgets.inactive.fg_stroke.color;
    let font = egui::TextStyle::Button.resolve(ui.style());
    ui.painter().text(pos2(rect.left() + 26.0, rect.center().y), Align2::LEFT_CENTER, label.trim(), font.clone(), ink);
    ui.painter().text(pos2(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, SubMenuButton::RIGHT_ARROW, font, ink);
    icon(ui, rect);
    if !open {
        ui.data_mut(|d| d.remove::<ERect>(id));
        return;
    }
    let area = egui::Area::new(id.with("area")).order(egui::Order::Foreground).fixed_pos(pos2(rect.right() + 6.0, rect.top() - 6.0)).show(ui.ctx(), |ui| {
        egui::Frame::menu(ui.style()).show(ui, |ui| {
            ui.set_min_width(140.0);
            add(ui);
        });
    });
    ui.data_mut(|d| d.insert_temp(id, area.response.rect));
}

fn body_menu(ui: &mut egui::Ui, cad: &mut Cad, body: usize) {
    let hidden = cad.hidden.clone();
    let was = move |i: usize| hidden.get(i).copied().unwrap_or(false);
    // Several bodies selected: the command applies to all of them.
    let mut group: Vec<usize> = cad.selection.iter().filter_map(|s| if let Sel::Body(b) = s { Some(*b) } else { None }).collect();
    if !group.contains(&body) {
        group = vec![body];
    }
    if was(body) {
        if crate::icons::menu_item(ui, "Show").clicked() {
            cad.set_hidden(|i| was(i) && !group.contains(&i));
            ui.close();
        }
    } else if crate::icons::menu_item(ui, "Hide").clicked() {
        cad.set_hidden(|i| was(i) || group.contains(&i));
        ui.close();
    }
    if cad.out.labels.is_empty() && crate::icons::menu_item(ui, "Rename (F2)").clicked() {
        cad.body_rename = Some((body, cad.body_name(body)));
        cad.bodies_open = true;
        ui.close();
    }
    if crate::icons::menu_item(ui, "Isolate").clicked() {
        cad.isolate(&group);
        ui.close();
    }
    if cad.is_isolated() && crate::icons::menu_item(ui, "Exit Isolate").clicked() {
        cad.exit_isolate();
        ui.close();
    }
    if cad.pm.is_none() && cad.sketch.is_none() && cad.out.bodies.get(body).is_some_and(|b| !b.surface) && crate::icons::menu_item(ui, "Move/Copy Body...").clicked() {
        cad.selection = group.iter().map(|b| Sel::Body(*b)).collect();
        commands::start_command(cad, CadCmd::CopyBody);
        ui.close();
    }
    if cad.pm.is_none() && cad.sketch.is_none() && !cad.in_assembly() && crate::icons::menu_item(ui, "Delete/Keep Body...").clicked() {
        delete_bodies(cad, &group);
        ui.close();
    }
    if cad.out.bodies.get(body).is_some_and(|b| !b.surface) && crate::icons::menu_item(ui, "Save Body as Part...").clicked() {
        crate::bodies::start(cad, Some(group.clone()));
        ui.close();
    }
    if !cad.in_assembly() && cad.out.bodies.get(body).is_some_and(|b| !b.surface) {
        let solid: Vec<usize> = group.iter().copied().filter(|b| cad.out.bodies.get(*b).is_some_and(|x| !x.surface)).collect();
        if export_bodies_menu(ui, cad, &solid) {
            ui.close();
        }
    }
    if cad.out.bodies.get(body).is_some_and(|b| !b.surface) {
        post_process_menu(ui, cad, &group);
    }
    if cad.hidden.contains(&true) && crate::icons::menu_item(ui, "Show All Bodies").clicked() {
        cad.set_hidden(|_| false);
        ui.close();
    }
}

/// The blue rollback bar; drag it up or down to roll the model back (see
/// [`rollback_drop`], once every row is laid out).
fn rollback_bar(ui: &mut egui::Ui, drawn: &mut bool) -> egui::Response {
    *drawn = true;
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 7.0), egui::Sense::drag());
    let col = if resp.hovered() || resp.dragged() { Color32::from_rgb(0, 90, 220) } else { Color32::from_rgb(70, 120, 200) };
    ui.painter().rect_filled(rect.shrink2(vec2(6.0, 1.5)), 2.0, col);
    let resp = resp.on_hover_text("Rollback bar — drag to roll back the model");
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    resp
}

/// Where the rollback bar dragged to `y` lands: before the first top-level
/// row whose middle is below it (the feature count: after them all), and the
/// height of that gap between rows.
pub(crate) fn rollback_target(rows: &[(usize, ERect)], y: f32, count: usize) -> (usize, f32) {
    match rows.iter().position(|(_, r)| y < r.center().y) {
        Some(k) => {
            let top = rows[k].1.top();
            let gap = if k > 0 { (rows[k - 1].1.bottom() + top) * 0.5 } else { top - 3.0 };
            (rows[k].0, gap)
        }
        None => (count, rows.last().map_or(y, |r| r.1.bottom() + 4.0)),
    }
}

fn dragged_row() -> egui::Id {
    egui::Id::new("tree_dragged_feature")
}

/// Can a feature be dragged to another place in the tree now? With a finger
/// only one that is selected, so that a swipe over the tree moves nothing.
fn can_reorder(ui: &egui::Ui, cad: &Cad, row: Sel) -> bool {
    let finger = crate::tablet::on() || ui.input(|i| i.any_touches());
    cad.pm.is_none() && cad.sketch.is_none() && !cad.lent && !cad.needs_rebuild && !cad.awaiting_sketch_plane && !crate::plugins::feature::open() && !crate::sketch3d::active(cad) && (!finger || cad.is_selected(row))
}

/// A feature dragged in the tree: a line shows where it goes, red where it
/// cannot (with the reason), and letting go moves it there. Features
/// selected with it go along.
fn reorder_drop(ui: &mut egui::Ui, cad: &mut Cad, rows: &[(usize, ERect)], tops: &[FeatureId]) {
    let Some(id) = ui.data(|d| d.get_temp::<FeatureId>(dragged_row())) else { return };
    let stop = |ui: &egui::Ui| ui.data_mut(|d| d.remove::<FeatureId>(dragged_row()));
    let Some(p) = ui.ctx().pointer_latest_pos().filter(|_| cad.doc.get(id).is_some()) else { return stop(ui) };
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return stop(ui);
    }
    let (left, right) = (ui.max_rect().left(), ui.max_rect().right());
    let view = ui.clip_rect();
    let mut ids: Vec<FeatureId> = vec![id];
    if cad.is_selected(Sel::Feature(id)) && tops.contains(&id) {
        ids = tops.iter().copied().filter(|t| cad.is_selected(Sel::Feature(*t))).collect();
    }
    let (at, y) = rollback_target(rows, p.y, cad.doc.features.len());
    // (Right above that row: what is shown under the one before stays clear.)
    let y = rows.iter().find(|r| r.0 == at).map_or(y, |r| r.1.top() - 1.0);
    let before = cad.doc.features.get(at).map(|f| f.id);
    let plan = cad.doc.moved(&ids, before);
    let inside = p.x > left - 20.0 && p.x < right + 20.0;
    if !ui.input(|i| i.pointer.primary_down()) {
        stop(ui);
        if inside {
            commands::move_features(cad, &ids, before);
        }
        return;
    }
    ui.ctx().request_repaint();
    // Near the top or the bottom, the tree goes on.
    let edge = 24.0;
    if p.y < view.top() + edge {
        ui.scroll_with_delta(vec2(0.0, 6.0));
    } else if p.y > view.bottom() - edge {
        ui.scroll_with_delta(vec2(0.0, -6.0));
    }
    let tip = match &plan {
        _ if !inside => None,
        Ok(_) => {
            ui.painter().hline(left + 6.0..=right - 6.0, y, egui::Stroke::new(2.0, Color32::from_rgb(0, 90, 220)));
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            Some(if ids.len() > 1 { format!("{} features", ids.len()) } else { cad.feature_name(id) })
        }
        Err(e) => {
            ui.painter().hline(left + 6.0..=right - 6.0, y, egui::Stroke::new(2.0, Color32::from_rgb(200, 0, 0)));
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            Some(e.clone())
        }
    };
    if let Some(t) = tip {
        egui::Area::new(dragged_row().with("tip")).fixed_pos(p + vec2(14.0, 12.0)).order(egui::Order::Tooltip).interactable(false).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| ui.add(egui::Label::new(t).wrap_mode(egui::TextWrapMode::Extend)));
        });
    }
}

/// While the rollback bar is dragged, a faint bar shows the gap it will
/// snap into when let go; letting go rolls the model back to there.
fn rollback_drop(ui: &mut egui::Ui, cad: &mut Cad, bar: &egui::Response, rows: &[(usize, ERect)]) {
    if !(bar.dragged() || bar.drag_stopped()) {
        return;
    }
    let Some(p) = ui.ctx().pointer_latest_pos() else { return };
    let (idx, y) = rollback_target(rows, p.y, cad.doc.features.len());
    if bar.dragged() {
        // The bar itself, faint, in the gap it snaps to; and a line.
        let r = ERect::from_center_size(pos2(bar.rect.center().x, y), bar.rect.size());
        ui.painter().rect_filled(r.shrink2(vec2(6.0, 1.5)), 2.0, Color32::from_rgba_unmultiplied(0, 90, 220, 190));
        ui.painter().hline(r.x_range(), y, egui::Stroke::new(2.0, Color32::from_rgb(0, 90, 220)));
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        ui.ctx().request_repaint();
    } else {
        let to = if idx >= cad.doc.features.len() { None } else { Some(idx) };
        if to != cad.doc.rollback {
            cad.doc.rollback = to;
            cad.needs_rebuild = true;
        }
    }
}

// ---------------------------------------------------------------------
// PropertyManager
// ---------------------------------------------------------------------

/// Text drawn twice, half a pixel apart: the UI font has no bold weight.
pub fn bold(p: &egui::Painter, pos: Pos2, text: &str, size: f32, color: Color32) {
    for dx in [0.0, 0.5] {
        p.text(pos + vec2(dx, 0.0), Align2::LEFT_CENTER, text, FontId::proportional(size), color);
    }
}

/// Expand / collapse triangle.
pub fn triangle(p: &egui::Painter, c: Pos2, open: bool) {
    let pts = if open { vec![c + vec2(-4.0, -2.5), c + vec2(4.0, -2.5), c + vec2(0.0, 3.5)] } else { vec![c + vec2(-2.5, -4.0), c + vec2(3.5, 0.0), c + vec2(-2.5, 4.0)] };
    p.add(egui::Shape::convex_polygon(pts, Color32::from_rgb(90, 95, 105), Stroke::NONE));
}

pub fn pm_header(ui: &mut egui::Ui, title: &str, icon: Icon) -> (bool, bool) {
    pm_title(ui, title, icon);
    let (mut ok, mut cancel) = (false, false);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ok = icon_button(ui, Icon::Check, 18.0, None, false, true, "OK").clicked();
        cancel = icon_button(ui, Icon::Cross, 18.0, None, false, true, "Cancel").clicked();
    });
    (ok, cancel)
}

/// The PropertyManager's title bar alone (a panel with no OK or Cancel).
pub fn pm_title(ui: &mut egui::Ui, title: &str, icon: Icon) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 30.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, HEADER_BG);
    paint(ui.painter(), ERect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), egui::Vec2::splat(20.0)), icon, true);
    bold(&ui.painter_at(rect), pos2(rect.left() + 34.0, rect.center().y), title, 14.0, Color32::from_rgb(25, 40, 70));
}

/// A SolidWorks-style group box: a full-width title bar that folds.
pub fn group_opt(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    group_icon(ui, title, None, add);
}

/// A folding group with an icon before its title.
pub fn group_icon(ui: &mut egui::Ui, title: &str, icon: Option<Icon>, add: impl FnOnce(&mut egui::Ui)) {
    let paint = icon.map(|i| move |ui: &egui::Ui, r: ERect| crate::icons::paint(ui.painter(), r, i, true));
    group_first(ui, title, paint.as_ref().map(|p| p as &dyn Fn(&egui::Ui, ERect)), true, add);
}

/// Opens a group that may be folded.
pub fn unfold(ctx: &egui::Context, title: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("pm_group", title.to_string())), true));
}

/// One that is open or folded at first, with whatever draws its icon.
pub fn group_first(ui: &mut egui::Ui, title: &str, icon: Option<&dyn Fn(&egui::Ui, ERect)>, first: bool, add: impl FnOnce(&mut egui::Ui)) {
    let id = egui::Id::new(("pm_group", title.to_string()));
    let mut open = ui.ctx().data_mut(|d| d.get_temp::<bool>(id)).unwrap_or(first);
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 23.0), egui::Sense::click());
    let fill = if resp.hovered() { Color32::from_rgb(205, 219, 238) } else { Color32::from_rgb(217, 226, 240) };
    ui.painter().rect_filled(rect, 0.0, fill);
    let mut x = rect.left() + 10.0;
    if let Some(icon) = icon {
        icon(ui, ERect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0)));
        x += 22.0;
    }
    bold(&ui.painter_at(rect), pos2(x, rect.center().y), title, 12.5, Color32::from_rgb(20, 45, 95));
    // Chevron at the right
    let c = pos2(rect.right() - 14.0, rect.center().y);
    let k = if open { -1.0 } else { 1.0 };
    ui.painter().add(egui::Shape::line(vec![c + vec2(-4.0, -2.0 * k), c + vec2(0.0, 2.0 * k), c + vec2(4.0, -2.0 * k)], Stroke::new(1.6, Color32::from_rgb(60, 80, 120))));
    if resp.clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(id, open));
    }
    if open {
        egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 10, top: 4, bottom: 6 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    }
}

/// Width of the icon column at the left of PropertyManager fields.
const ICON_COL: f32 = 24.0;

/// A row whose field lines up with those that have an icon.
fn field_row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(ICON_COL, 22.0), egui::Sense::hover());
        add(ui);
    });
}

/// The name before a drop-down list, as wide in every row.
pub fn name_cell(ui: &mut egui::Ui, name: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(62.0, 22.0), egui::Sense::hover());
    ui.painter_at(r).text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.5), Color32::from_rgb(30, 32, 36));
}

/// Drop-down list filling the rest of the row.
pub fn combo(ui: &mut egui::Ui, id: &str, text: &str, add: impl FnOnce(&mut egui::Ui)) {
    let w = (ui.available_width() - 2.0).max(60.0);
    ui.spacing_mut().interact_size.y = 22.0;
    egui::ComboBox::from_id_salt(id.to_string()).width(w).truncate().selected_text(text.to_string()).show_ui(ui, add);
}

/// Group box switched on and off by a checkbox in its title bar.
/// A PropertyManager that is scrolled leaves room for the scroll bar: it
/// would lie on the arrows of the fields.
pub(crate) fn scroll_beside(ui: &mut egui::Ui) {
    let bar = &mut ui.spacing_mut().scroll;
    bar.floating_allocated_width = bar.bar_width;
}

pub(crate) fn group_check(ui: &mut egui::Ui, title: &str, on: &mut bool, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 23.0), egui::Sense::click());
    let fill = if resp.hovered() { Color32::from_rgb(205, 219, 238) } else { Color32::from_rgb(217, 226, 240) };
    ui.painter().rect_filled(rect, 0.0, fill);
    if resp.clicked() {
        *on = !*on;
    }
    let b = ERect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), egui::Vec2::splat(13.0));
    ui.painter().rect(b, 1.0, Color32::WHITE, Stroke::new(1.0, Color32::from_rgb(110, 120, 140)), StrokeKind::Inside);
    if *on {
        let c = b.center();
        ui.painter().add(egui::Shape::line(vec![c + vec2(-3.5, 0.0), c + vec2(-1.0, 3.0), c + vec2(4.0, -3.5)], Stroke::new(1.8, Color32::from_rgb(20, 45, 95))));
    }
    let col = if *on { Color32::from_rgb(20, 45, 95) } else { Color32::from_rgb(95, 110, 135) };
    bold(&ui.painter_at(rect), pos2(rect.left() + 30.0, rect.center().y), title, 12.5, col);
    let c = pos2(rect.right() - 14.0, rect.center().y);
    let k = if *on { -1.0 } else { 1.0 };
    ui.painter().add(egui::Shape::line(vec![c + vec2(-4.0, -2.0 * k), c + vec2(0.0, 2.0 * k), c + vec2(4.0, -2.0 * k)], Stroke::new(1.6, Color32::from_rgb(60, 80, 120))));
    if *on {
        egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 10, top: 4, bottom: 6 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    }
}

/// A SolidWorks-style selection box (light blue when active).
pub fn sel_box(ui: &mut egui::Ui, items: &[String], focused: bool, empty_hint: &str) -> egui::Response {
    let rows = items.len().clamp(2, 8) as f32;
    ui.horizontal(|ui| {
        // Blue diamond, as in front of SolidWorks' selection boxes
        let (icon, _) = ui.allocate_exact_size(vec2(ICON_COL, 22.0), egui::Sense::hover());
        let c = icon.center();
        ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -7.0), c + vec2(7.0, 0.0), c + vec2(0.0, 7.0), c + vec2(-7.0, 0.0)], Color32::from_rgb(120, 170, 235), Stroke::new(1.0, Color32::from_rgb(40, 90, 170))));
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(w, rows * 18.0 + 6.0), egui::Sense::click());
        let (fill, line) = if focused { (Color32::from_rgb(205, 228, 250), ACCENT) } else { (Color32::WHITE, Color32::from_rgb(160, 168, 180)) };
        ui.painter().rect(rect, 0.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        let p = ui.painter_at(rect.shrink(1.0));
        if items.is_empty() {
            let g = p.layout(empty_hint.to_string(), FontId::proportional(11.5), Color32::from_rgb(110, 118, 130), w - 12.0);
            p.galley(rect.min + vec2(6.0, 4.0), g, Color32::GRAY);
        }
        for (i, t) in items.iter().enumerate() {
            p.text(rect.min + vec2(6.0, 12.0 + i as f32 * 18.0), Align2::LEFT_CENTER, t, FontId::proportional(12.5), Color32::from_rgb(20, 20, 20));
        }
        resp
    })
    .inner
}

/// What was taken out of a selection list.
#[derive(Clone, Copy)]
pub enum Removed {
    One(usize),
    All,
}

impl Removed {
    pub fn from<T>(self, v: &mut Vec<T>) {
        match self {
            Removed::One(i) if i < v.len() => {
                v.remove(i);
            }
            Removed::One(_) => {}
            Removed::All => v.clear(),
        }
    }
}

pub struct SelList {
    pub clicked: bool,
    pub removed: Option<Removed>,
    /// Item to point out in the graphics area.
    pub hot: Option<usize>,
}

/// In these lists the Delete key belongs to the sketch.
const SKETCH_HINT: &str = "Click or box-select entities";

/// `id`, or another one if something was drawn with it already: Direction 1
/// and Direction 2 have fields of one name in groups of one kind. Two things
/// with one id take each other's clicks.
fn own_id(ctx: &egui::Context, id: egui::Id) -> egui::Id {
    let pass = ctx.cumulative_pass_nr();
    let n = ctx.data_mut(|d| {
        let (of, used) = d.get_temp_mut_or_default::<(u64, std::collections::HashMap<egui::Id, u32>)>(egui::Id::new("ids_used"));
        if *of != pass {
            *of = pass;
            used.clear();
        }
        let n = used.entry(id).or_insert(0);
        *n += 1;
        *n - 1
    });
    if n == 0 { id } else { id.with(("again", n)) }
}

/// Selection box whose items can be taken out one by one: with the x, with
/// the Delete key, or from the right-click menu.
pub fn sel_list(ui: &mut egui::Ui, items: &[String], focused: bool, empty_hint: &str) -> SelList {
    let id = own_id(ui.ctx(), egui::Id::new(("sel_list", empty_hint)));
    let old = ui.ctx().data_mut(|d| d.get_temp::<usize>(id)).filter(|i| *i < items.len());
    let mut picked = old;
    let mut out = SelList { clicked: false, removed: None, hot: None };
    ui.horizontal(|ui| {
        let (icon, _) = ui.allocate_exact_size(vec2(ICON_COL, 22.0), egui::Sense::hover());
        let c = icon.center();
        ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -7.0), c + vec2(7.0, 0.0), c + vec2(0.0, 7.0), c + vec2(-7.0, 0.0)], Color32::from_rgb(120, 170, 235), Stroke::new(1.0, Color32::from_rgb(40, 90, 170))));
        let w = ui.available_width();
        let rows = items.len().clamp(2, 8) as f32;
        let (rect, resp) = ui.allocate_exact_size(vec2(w, rows * 18.0 + 6.0), egui::Sense::click());
        let (fill, line) = if focused { (Color32::from_rgb(205, 228, 250), ACCENT) } else { (Color32::WHITE, Color32::from_rgb(160, 168, 180)) };
        ui.painter().rect(rect, 0.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        if resp.clicked() {
            out.clicked = true;
            picked = None;
        }
        if items.is_empty() {
            let p = ui.painter_at(rect.shrink(1.0));
            let g = p.layout(empty_hint.to_string(), FontId::proportional(11.5), Color32::from_rgb(110, 118, 130), w - 12.0);
            p.galley(rect.min + vec2(6.0, 4.0), g, Color32::GRAY);
            return;
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(3.0)).layout(egui::Layout::top_down(egui::Align::Min)).id_salt(id));
        child.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().id_salt(id).max_height(rows * 18.0).auto_shrink([false, false]).show(&mut child, |ui| {
            for (i, t) in items.iter().enumerate() {
                let (r, row) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), egui::Sense::click());
                let over = ui.rect_contains_pointer(r);
                if picked == Some(i) {
                    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(120, 175, 235));
                } else if over {
                    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(180, 212, 245));
                }
                let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                p.text(pos2(r.left() + 4.0, r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(12.5), Color32::from_rgb(20, 20, 20));
                if over || picked == Some(i) {
                    let xr = ERect::from_center_size(pos2(r.right() - 9.0, r.center().y), egui::Vec2::splat(16.0));
                    let x = ui.interact(xr, id.with(("x", i)), egui::Sense::click());
                    let col = if x.hovered() { Color32::from_rgb(200, 0, 0) } else { Color32::from_rgb(70, 80, 95) };
                    for s in [1.0, -1.0] {
                        ui.painter().line_segment([xr.center() + vec2(-3.5, -3.5 * s), xr.center() + vec2(3.5, 3.5 * s)], Stroke::new(1.6, col));
                    }
                    if x.clicked() {
                        out.removed = Some(Removed::One(i));
                    }
                }
                if row.clicked() || row.secondary_clicked() {
                    out.clicked = true;
                    picked = Some(i);
                }
                if over || (picked == Some(i) && out.hot.is_none()) {
                    out.hot = Some(i);
                }
                row.context_menu(|ui| {
                    if crate::icons::menu_item(ui, "Delete").clicked() {
                        out.removed = Some(Removed::One(i));
                        ui.close();
                    }
                    if crate::icons::menu_item(ui, "Clear Selections").clicked() {
                        out.removed = Some(Removed::All);
                        ui.close();
                    }
                });
            }
        });
        // Not while a number is being typed.
        if let (Some(i), true) = (picked, ui.ctx().memory(|m| m.focused().is_none())) {
            if focused && empty_hint != SKETCH_HINT && ui.input(|x| x.key_pressed(egui::Key::Delete)) {
                out.removed = Some(Removed::One(i));
            }
        }
    });
    if out.removed.is_some() {
        picked = None;
        out.hot = None;
    }
    ui.ctx().data_mut(|d| match picked {
        Some(i) => {
            d.insert_temp(id, i);
        }
        None => {
            d.remove::<usize>(id);
        }
    });
    out
}

/// Draw the small icon of a common field. Returns false if it has none.
fn field_icon(p: &egui::Painter, r: ERect, label: &str) -> bool {
    let c = r.center();
    let ink = Stroke::new(1.3, Color32::from_rgb(60, 70, 90));
    let blue = Stroke::new(1.6, Color32::from_rgb(30, 100, 210));
    match label {
        "D1" | "D2" | "Distance" | "Spacing" => {
            let t = match label {
                "D1" => "D1",
                "D2" => "D2",
                _ => "D",
            };
            for x in [-8.0, 8.0] {
                p.line_segment([c + vec2(x, 0.0), c + vec2(x, 8.0)], ink);
            }
            p.line_segment([c + vec2(-8.0, 5.0), c + vec2(8.0, 5.0)], blue);
            p.text(c + vec2(0.0, -4.0), Align2::CENTER_CENTER, t, FontId::proportional(10.0), Color32::from_rgb(40, 50, 70));
        }
        "Radius" => {
            let pts = (0..=10).map(|i| { let a = i as f32 * std::f32::consts::FRAC_PI_2 / 10.0; c + vec2(-7.0 + 14.0 * a.sin(), 7.0 - 14.0 * a.cos()) }).collect();
            p.add(egui::Shape::line(pts, blue));
            p.line_segment([c + vec2(-7.0, 7.0), c + vec2(3.0, -3.0)], ink);
        }
        "Angle" => {
            p.line_segment([c + vec2(-8.0, 6.0), c + vec2(8.0, 6.0)], ink);
            p.line_segment([c + vec2(-8.0, 6.0), c + vec2(5.0, -7.0)], ink);
            let pts = (0..=6).map(|i| { let a = i as f32 * std::f32::consts::FRAC_PI_4 / 6.0; c + vec2(-8.0 + 10.0 * a.cos(), 6.0 - 10.0 * a.sin()) }).collect();
            p.add(egui::Shape::line(pts, blue));
        }
        "Instances" | "Copies" => {
            p.text(c, Align2::CENTER_CENTER, "#", FontId::proportional(15.0), Color32::from_rgb(40, 90, 170));
        }
        "Thickness" => {
            p.rect_stroke(ERect::from_center_size(c, vec2(16.0, 12.0)), 0.0, ink, StrokeKind::Inside);
            p.rect_stroke(ERect::from_center_size(c, vec2(9.0, 5.0)), 0.0, blue, StrokeKind::Inside);
        }
        _ => return false,
    }
    true
}

/// The icon before a field that shows its name: an angle, a count, a length
/// across or along, a round one, or the axis it goes along.
fn kind_icon(p: &egui::Painter, r: ERect, label: &str, unit: &str) {
    let c = r.center();
    let ink = Stroke::new(1.3, Color32::from_rgb(60, 70, 90));
    let blue = Stroke::new(1.6, Color32::from_rgb(30, 100, 210));
    let has = |t: &[&str]| t.iter().any(|t| label.contains(t));
    let axis = label.split_whitespace().last().map(|w| w.trim_start_matches('Δ'));
    if let Some(i) = ["X", "Y", "Z"].iter().position(|a| axis == Some(*a)) {
        // The arrow of that axis.
        let (col, d) = [(Color32::from_rgb(214, 52, 44), vec2(1.0, 0.0)), (Color32::from_rgb(36, 152, 66), vec2(0.0, -1.0)), (Color32::from_rgb(28, 100, 214), vec2(-0.75, 0.66))][i];
        let n = vec2(-d.y, d.x);
        let (a, b) = (c - d * 8.0, c + d * 8.0);
        p.line_segment([a, b - d * 4.0], Stroke::new(1.8, col));
        p.add(egui::Shape::convex_polygon(vec![b, b - d * 6.0 + n * 3.4, b - d * 6.0 - n * 3.4], col, Stroke::NONE));
        p.circle_filled(a, 2.0, Color32::from_rgb(60, 70, 90));
    } else if unit == "°" {
        field_icon(p, r, "Angle");
    } else if has(&["Radius", "radius"]) {
        field_icon(p, r, "Radius");
    } else if has(&["Dia", "Diameter", "Hole", "Bead"]) && !has(&["Depth"]) {
        p.circle_stroke(c, 6.0, blue);
        p.line_segment([c + vec2(-7.0, 7.0), c + vec2(7.0, -7.0)], ink);
    } else if has(&["Thickness"]) {
        field_icon(p, r, "Thickness");
    } else if has(&["Number", "Instances", "Sides", "Per quarter"]) {
        field_icon(p, r, "Instances");
    } else if has(&["Revolutions", "Pitch"]) {
        // A thread, and one step of it.
        let pts = (0..7).map(|i| c + vec2(if i % 2 == 0 { -6.0 } else { -1.0 }, -7.5 + 2.5 * i as f32)).collect();
        p.add(egui::Shape::line(pts, ink));
        p.line_segment([c + vec2(5.0, -5.0), c + vec2(5.0, 0.0)], blue);
        for y in [-5.0, 0.0] {
            p.line_segment([c + vec2(2.5, y), c + vec2(7.5, y)], blue);
        }
    } else if matches!(unit, "m/s" | "mm/s" | "m/s²") {
        // Something that goes, and what it leaves behind.
        p.arrow(c + vec2(-3.0, 0.0), vec2(9.0, 0.0), blue);
        for (y, x) in [(-4.0, -4.0), (0.0, -7.0), (4.0, -4.0)] {
            p.line_segment([c + vec2(x, y), c + vec2(x + 4.0, y)], ink);
        }
    } else if unit != "mm" {
        // A share or a factor.
        p.line_segment([c + vec2(-5.0, 6.0), c + vec2(5.0, -6.0)], ink);
        p.circle_stroke(c + vec2(-4.5, -4.0), 2.6, blue);
        p.circle_stroke(c + vec2(4.5, 4.0), 2.6, blue);
    } else {
        // A length: upright for heights and depths.
        let up = has(&["Height", "height", "Depth", "up"]);
        let at = |x: f32, y: f32| if up { c + vec2(y, x) } else { c + vec2(x, y) };
        for x in [-8.0, 8.0] {
            p.line_segment([at(x, -5.0), at(x, 5.0)], ink);
        }
        p.line_segment([at(-7.0, 0.0), at(7.0, 0.0)], blue);
        for s in [-1.0, 1.0] {
            p.add(egui::Shape::convex_polygon(vec![at(7.5 * s, 0.0), at(3.5 * s, 2.6), at(3.5 * s, -2.6)], blue.color, Stroke::NONE));
        }
    }
}

/// Number box with up/down arrows, behind an icon or a label. Accepts
/// arithmetic such as 50/2+5.
pub fn num_field(ui: &mut egui::Ui, label: &str, v: &mut f64, speed: f64, range: std::ops::RangeInclusive<f64>, unit: &str) -> bool {
    let place = v as *const f64 as usize;
    num_field_of(ui, label, v, place, speed, range, unit)
}

/// `place`: the address of the value that is edited, if `v` is a copy of it.
fn num_field_of(ui: &mut egui::Ui, label: &str, v: &mut f64, place: usize, speed: f64, range: std::ops::RangeInclusive<f64>, unit: &str) -> bool {
    ui.horizontal(|ui| {
        let id = ui.id().with((label.to_string(), "num"));
        let probe = ERect::from_min_size(ui.cursor().min, vec2(ICON_COL, 22.0));
        if field_icon(ui.painter(), probe, label) {
            ui.allocate_exact_size(vec2(ICON_COL, 22.0), egui::Sense::hover()).1.on_hover_text(label);
        } else {
            // Its kind, its name, and the box, which begins at the same place
            // in every row unless a longer name needs the room.
            let (all, gap) = (ui.available_width(), ui.spacing().item_spacing.x);
            let icon = ui.allocate_exact_size(vec2(ICON_COL, 22.0), egui::Sense::hover()).0;
            kind_icon(ui.painter(), icon, label, unit);
            let text = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(12.5), Color32::BLACK).size().x + 2.0;
            let most = (all - ICON_COL - 2.0 * gap - 80.0).max(50.0);
            let (r, resp) = ui.allocate_exact_size(vec2(text.max((all * 0.56 - ICON_COL - 2.0 * gap).min(120.0)).min(most), 22.0), egui::Sense::hover());
            if text > r.width() {
                resp.on_hover_text(label);
            }
            ui.painter_at(r).text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(12.5), Color32::from_rgb(30, 32, 36));
        }
        spin_box_of(ui, id, v, place, speed, None, range, unit)
    })
    .inner
}

/// The number box of num_field alone (white, with up/down arrows), as wide
/// as the room left in the row. `step`: what an arrow adds (else from the
/// speed). A unit of "mm" is a length, shown in the document's units.
#[allow(clippy::too_many_arguments)]
fn spin_box_of(ui: &mut egui::Ui, id: egui::Id, v: &mut f64, place: usize, speed: f64, step: Option<f64>, range: std::ops::RangeInclusive<f64>, unit: &str) -> bool {
    {
        let id = own_id(ui.ctx(), id);
        let w = ui.available_width().max(60.0);
        let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), egui::Sense::hover());
        let fill = if ui.is_enabled() { Color32::WHITE } else { Color32::from_rgb(240, 240, 242) };
        ui.painter().rect(rect, 0.0, fill, Stroke::new(1.0, Color32::from_rgb(160, 168, 180)), StrokeKind::Inside);
        let split = rect.right() - 17.0;
        let field = ERect::from_min_max(rect.min + vec2(1.0, 1.0), pos2(split, rect.bottom() - 1.0));
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(field).layout(egui::Layout::left_to_right(egui::Align::Center)));
        child.spacing_mut().interact_size = field.size();
        child.spacing_mut().button_padding = vec2(5.0, 0.0);
        for k in [&mut child.visuals_mut().widgets.inactive] {
            k.weak_bg_fill = Color32::TRANSPARENT;
            k.bg_stroke = Stroke::NONE;
        }
        // Lengths are kept in mm, and shown and typed in the document's units.
        let length = unit == "mm";
        let u = crate::units::now();
        let shown = move |v: f64| {
            if length {
                let d = u.decimals as usize;
                let s = format!("{:.*}", d + 1, u.from_mm(v));
                let short = s.trim_end_matches('0').trim_end_matches('.');
                // Two places, unless there are more.
                if short.len() + 1 < s.len() || d == 0 { format!("{:.*}", d, u.from_mm(v)) } else { short.to_string() }
            } else {
                let s = format!("{v:.3}");
                // 4 instances, not 4.0.
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
        };
        let (old, old_text) = (*v, shown(*v));
        let full = format!("{}{}", shown(old), if length { u.length.symbol() } else { unit });
        match crate::field_eq::show(ui, id, place, rect, unit, old, &full) {
            crate::field_eq::Field::Plain => {}
            crate::field_eq::Field::Done => return false,
            crate::field_eq::Field::Value(x) => {
                *v = x.clamp(*range.start(), *range.end());
                return true;
            }
        }
        let drag = egui::DragValue::new(&mut *v).update_while_editing(false)
            .speed(speed)
            .range(range.clone())
            .suffix(if length { u.length.symbol().to_string() } else { unit.to_string() })
            .max_decimals(if length { 6 } else { 3 })
            .custom_formatter(move |v, _| shown(v))
            .custom_parser(move |s| {
                // Left as it is, nothing is rounded.
                if s.trim() == old_text {
                    return Some(old);
                }
                if length { crate::units::parse(s) } else { eval_expr(s.trim().trim_end_matches(['°', '%'])) }
            });
        let resp = child.add(drag);
        let mut changed = resp.changed();
        if resp.has_focus() {
            if let Some(t) = crate::field_eq::typed(ui) {
                crate::field_eq::begin(id, place, &t, rect, unit, old);
            }
        }
        // Up / down arrows
        let mid = rect.center().y;
        let boxes = [(ERect::from_min_max(pos2(split, rect.top()), pos2(rect.right(), mid)), 1.0f64), (ERect::from_min_max(pos2(split, mid), rect.max), -1.0)];
        for (r, sign) in boxes {
            let resp = ui.interact(r, id.with(sign > 0.0), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r.shrink(1.0), 0.0, Color32::from_rgb(214, 230, 248));
            }
            let (c, k) = (r.center(), sign as f32);
            ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-3.5, 1.8 * k), c + vec2(3.5, 1.8 * k), c + vec2(0.0, -2.2 * k)], Color32::from_rgb(80, 90, 110), Stroke::NONE));
            if resp.clicked() {
                let snap = step.is_some();
                let step = match u.length {
                    _ if snap => step.unwrap_or(1.0),
                    _ if !length => (speed * 2.0).max(1.0),
                    crate::units::Length::Inch | crate::units::Length::Foot => 2.54,
                    crate::units::Length::Micrometer => 0.01,
                    _ => (speed * 2.0).max(1.0),
                };
                // On the step, not off it by what was typed.
                let next = if snap { ((*v / step) + sign).round() * step } else { *v + sign * step };
                *v = next.clamp(*range.start(), *range.end());
                changed = true;
            }
        }
        changed
    }
}

fn count_field(ui: &mut egui::Ui, label: &str, n: &mut u32) {
    let mut v = *n as f64;
    let place = n as *const u32 as usize;
    if num_field_of(ui, label, &mut v, place, 0.1, 1.0..=500.0, "") {
        *n = v.round().max(1.0) as u32;
    }
}

pub fn mm_field(ui: &mut egui::Ui, label: &str, v: &mut f64, min: f64) -> bool {
    num_field(ui, label, v, 0.5, min..=1e6, "mm")
}

/// Small green square with a relation symbol.
pub(crate) fn relation_badge(p: &egui::Painter, c: Pos2, name: &str, bad: bool) {
    let glyph = match name {
        "Horizontal" => "—",
        "Vertical" => "|",
        "Parallel" => "//",
        "Perpendicular" => "L",
        "Collinear" => "C",
        "Angle" => "A",
        "Mid Plane" => "M",
        "Equal" | "Equal Slots" => "=",
        "Tangent" => "T",
        "Symmetric" => "S",
        "Concentric" => "O",
        "Midpoint" => "M",
        "Fix" => "F",
        "Coincident" => "x",
        "On Edge" => "E",
        "Pierce" => "P",
        _ => "D",
    };
    let (fill, ink) = if bad { (Color32::from_rgb(255, 222, 222), Color32::from_rgb(190, 0, 0)) } else { (Color32::from_rgb(216, 242, 216), Color32::from_rgb(30, 120, 30)) };
    p.rect(ERect::from_center_size(c, egui::Vec2::splat(16.0)), 2.0, fill, Stroke::new(1.0, ink), StrokeKind::Inside);
    p.text(c, Align2::CENTER_CENTER, glyph, FontId::proportional(11.0), ink);
}

/// List box of relations; returns the index whose x was clicked.
fn relation_list(ui: &mut egui::Ui, items: &[(String, &'static str, bool)]) -> Option<usize> {
    let w = ui.available_width();
    let h = items.len().max(3) as f32 * 22.0 + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    ui.painter().rect(rect, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_rgb(160, 168, 180)), StrokeKind::Inside);
    let mut out = None;
    for (i, (label, name, bad)) in items.iter().enumerate() {
        let r = ERect::from_min_size(rect.min + vec2(2.0, 2.0 + i as f32 * 22.0), vec2(w - 4.0, 22.0));
        let hover = ui.rect_contains_pointer(r);
        if hover {
            ui.painter().rect_filled(r, 0.0, Color32::from_rgb(229, 241, 251));
        }
        relation_badge(ui.painter(), pos2(r.left() + 13.0, r.center().y), name, *bad);
        let col = if *bad { Color32::from_rgb(190, 0, 0) } else { Color32::from_rgb(20, 20, 20) };
        ui.painter_at(r).text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(12.5), col);
        let x = ERect::from_center_size(pos2(r.right() - 12.0, r.center().y), egui::Vec2::splat(18.0));
        let del = ui.interact(x, egui::Id::new(("rel_del", i)), egui::Sense::click()).on_hover_text("Delete relation");
        if hover {
            let c = if del.hovered() { Color32::from_rgb(200, 0, 0) } else { Color32::GRAY };
            ui.painter().text(x.center(), Align2::CENTER_CENTER, "x", FontId::proportional(13.0), c);
        }
        if del.clicked() {
            out = Some(i);
        }
    }
    out
}

/// Round "i" badge with the definition state.
fn info_row(ui: &mut egui::Ui, text: &str, color: Color32) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), egui::Sense::hover());
    let c = pos2(r.left() + 9.0, r.center().y);
    ui.painter().circle_filled(c, 8.0, Color32::from_rgb(40, 110, 210));
    ui.painter().text(c, Align2::CENTER_CENTER, "i", FontId::proportional(12.0), Color32::WHITE);
    bold(&ui.painter_at(r), pos2(r.left() + 24.0, r.center().y), text, 12.5, color);
}

/// Feature Scope: which bodies the feature merges with or cuts.
fn scope_panel(ui: &mut egui::Ui, cad: &Cad, pm: &mut PmState, hot: &mut Option<Sel>) {
    let own_body = match &mut pm.draft {
        FeatureKind::Extrude { cut: false, params, .. } => !params.merge,
        FeatureKind::Revolve { cut: false, .. } | FeatureKind::Sweep { cut: false, .. } | FeatureKind::Loft { cut: false, .. } => {
            let mut merge = !pm.scope.separate;
            group_opt(ui, "Options", |ui| {
                ui.checkbox(&mut merge, "Merge result");
            });
            pm.scope.separate = !merge;
            !merge
        }
        // What is mirrored joins what it touches, unless asked not to.
        FeatureKind::Mirror { more, .. } => {
            let mut merge = !pm.scope.separate;
            group_opt(ui, "Options", |ui| {
                ui.checkbox(&mut merge, "Merge solids").on_hover_text("Off: the mirrored copy stays a body of its own, even where it touches.");
                ui.checkbox(&mut more.visual, "Propagate visual properties").on_hover_text("What is mirrored gets the appearance of the features mirrored.");
            });
            pm.scope.separate = !merge;
            false
        }
        _ => false,
    };
    // A boss always has the choice; a cut only when there are several bodies.
    let boss = matches!(&pm.draft, FeatureKind::Extrude { cut: false, .. } | FeatureKind::Revolve { cut: false, .. } | FeatureKind::Sweep { cut: false, .. } | FeatureKind::Loft { cut: false, .. });
    let several = cad.out.bodies.iter().filter(|b| !b.surface).count() > if boss { 0 } else { 1 };
    if !pm.draft.has_scope() || own_body || (!several && pm.scope.all) {
        if pm.focus == PmFocus::Scope {
            pm.focus = first_focus(&pm.draft);
        }
        return;
    }
    // Bodies picked the old way, through the scope, go to Bodies to Mirror.
    if let FeatureKind::Mirror { features, bodies, .. } = &mut pm.draft {
        if features.is_empty() && bodies.is_empty() && !pm.scope.all && !pm.scope.bodies.is_empty() {
            *bodies = std::mem::take(&mut pm.scope.bodies);
            pm.scope.all = true;
        }
    }
    // Only bodies: there is no Feature Scope.
    if matches!(&pm.draft, FeatureKind::Mirror { features, .. } | FeatureKind::LinearPattern { features, .. } | FeatureKind::CircularPattern { features, .. } if features.is_empty()) {
        if pm.focus == PmFocus::Scope {
            pm.focus = first_focus(&pm.draft);
        }
        return;
    }
    group_opt(ui, "Feature Scope", |ui| {
        let was = pm.scope.all;
        let selected = !pm.scope.all || pm.scope.auto;
        if ui.radio(!selected, "All bodies").clicked() {
            pm.scope.all = true;
            pm.scope.auto = false;
        }
        if ui.radio(selected, "Selected bodies").clicked() && !selected {
            pm.scope.set_auto(false);
        }
        if selected {
            let mut auto = pm.scope.all;
            if ui.checkbox(&mut auto, "Auto-select").changed() {
                pm.scope.set_auto(auto);
            }
        }
        if was && !pm.scope.all {
            pm.focus = PmFocus::Scope;
        } else if !was && pm.scope.all && pm.focus == PmFocus::Scope {
            pm.focus = first_focus(&pm.draft);
        }
        if !pm.scope.all {
            let items: Vec<String> = pm.scope.bodies.iter().map(|m| cad.find_body(m).map(|b| cad.body_name(b)).unwrap_or_else(|| "(missing body)".to_string())).collect();
            let l = sel_list(ui, &items, pm.focus == PmFocus::Scope, "Click the bodies to affect");
            if l.clicked {
                pm.focus = PmFocus::Scope;
            }
            if let Some(b) = l.hot.and_then(|i| pm.scope.bodies.get(i)).and_then(|m| cad.find_body(m)) {
                *hot = Some(Sel::Body(b));
            }
            if let Some(r) = l.removed {
                r.from(&mut pm.scope.bodies);
            }
        }
    });
}

/// The Selected Contours box of Extrude and Revolve: the sketch, or the
/// areas of it picked in the graphics area.
fn contours_box(ui: &mut egui::Ui, cad: &mut Cad, focus: &mut PmFocus, sketch: &mut FeatureId, picks: &mut Vec<[f64; 2]>) {
    group_opt(ui, "Selected Contours", |ui| {
        let name = (*sketch != NO_SKETCH).then(|| cad.feature_name(*sketch));
        let items: Vec<String> = match &name {
            None => vec![],
            Some(n) if picks.is_empty() => vec![n.clone()],
            Some(n) => (1..=picks.len()).map(|i| format!("{n}-Region<{i}>")).collect(),
        };
        let l = sel_list(ui, &items, matches!(*focus, PmFocus::Sketch | PmFocus::Contours), "Select a sketch, or a plane/face to sketch on");
        if l.clicked {
            *focus = if *sketch == NO_SKETCH { PmFocus::Sketch } else { PmFocus::Contours };
        }
        let clear = !items.is_empty() && ui.small_button("Clear Selections").clicked();
        let removed = l.removed.or(clear.then_some(Removed::All));
        if let Some(r) = removed {
            if picks.is_empty() {
                *sketch = NO_SKETCH;
                *focus = PmFocus::Sketch;
            } else {
                r.from(picks);
                *focus = PmFocus::Contours;
            }
        }
        if *focus == PmFocus::Contours && *sketch != NO_SKETCH {
            // Found now, so that the areas are shaded before the pointer
            // comes over them.
            crate::contours::areas(cad, *sketch);
            let tip = if picks.is_empty() { "Click the areas of the sketch to use." } else { "Click an area again to leave it out." };
            ui.label(egui::RichText::new(tip).size(11.5).color(Color32::from_rgb(70, 80, 95)));
        }
    });
}

fn plane_name(cad: &Cad, p: &PlaneRef) -> String {
    match p {
        PlaneRef::Std(s) => s.name().to_string(),
        PlaneRef::Feature(id) => cad.feature_name(*id),
        PlaneRef::Face(_) => "Face<1>".to_string(),
    }
}

/// Revolve Type of a direction.
fn revolve_type(ui: &mut egui::Ui, i: usize, more: &mut RevolveMore, mid_plane: Option<&mut bool>) {
    let mid = mid_plane.as_ref().is_some_and(|m| **m);
    let name = |e: RevolveEnd| match e {
        RevolveEnd::Blind => "Blind",
        RevolveEnd::UpToVertex => "Up To Vertex",
        RevolveEnd::UpToSurface => "Up To Surface",
    };
    let mut now = (more.ends[i], mid);
    combo(ui, ["revolve_type1", "revolve_type2"][i], if mid { "Mid-Plane" } else { name(now.0) }, |ui| {
        for e in [RevolveEnd::Blind, RevolveEnd::UpToVertex, RevolveEnd::UpToSurface] {
            ui.selectable_value(&mut now, (e, false), name(e));
        }
        if mid_plane.is_some() {
            ui.selectable_value(&mut now, (RevolveEnd::Blind, true), "Mid-Plane");
        }
    });
    if now.0 != more.ends[i] {
        more.up_to[i] = None;
    }
    more.ends[i] = now.0;
    if let Some(m) = mid_plane {
        *m = now.1;
    }
}

fn body_label(cad: &Cad, m: &BodyMark) -> String {
    crate::looks::body_for(&cad.out, m).map_or_else(|| "Body<1>".to_string(), |b| cad.body_name(b))
}

/// The box for a plane or flat face, or a vertex, that an extrusion begins or
/// ends at; `mine` is its focus.
const SURFACE_HINT: &str = "Select a plane, or a flat or round face";
const TRANSLATE_HINT: &str = "Moves the surface along the extrusion as it is. Off, a round surface grows or shrinks by the offset";

fn up_to_box(ui: &mut egui::Ui, cad: &Cad, to: &mut Option<UpTo>, focus: &mut PmFocus, mine: PmFocus, vertex: bool) {
    up_to_list(ui, cad, to, focus, mine, vertex, "Select a planar face or a plane");
}

fn up_to_list(ui: &mut egui::Ui, cad: &Cad, to: &mut Option<UpTo>, focus: &mut PmFocus, mine: PmFocus, vertex: bool, hint: &str) {
    let items = match to {
        Some(UpTo::Surface(p)) if !vertex => vec![plane_name(cad, p)],
        Some(UpTo::Vertex(..)) if vertex => vec!["Vertex<1>".to_string()],
        _ => vec![],
    };
    // Ready to pick as soon as it is chosen, unless something else is being
    // picked.
    let id = egui::Id::new(("up_to_box", format!("{mine:?}"), vertex));
    if items.is_empty() && !ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        *focus = mine;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, items.is_empty()));
    let l = sel_list(ui, &items, *focus == mine, if vertex { "Click an edge near the vertex" } else { hint });
    if l.clicked {
        *focus = mine;
    }
    if l.removed.is_some() {
        *to = None;
        *focus = mine;
    }
}

/// Where picks go when the Feature Scope no longer takes them.
fn first_focus(k: &FeatureKind) -> PmFocus {
    match k {
        FeatureKind::Sweep { .. } => PmFocus::Profile,
        FeatureKind::Loft { .. } => PmFocus::Sections,
        FeatureKind::Hole { .. } => PmFocus::Idle,
        FeatureKind::Mirror { .. } | FeatureKind::LinearPattern { .. } | FeatureKind::CircularPattern { .. } => PmFocus::Features,
        FeatureKind::Extra(_) => PmFocus::Extra(0),
        _ => PmFocus::Sketch,
    }
}

/// Enter pressed for OK in a PropertyManager: not the Enter that ends typing
/// a value, chooses in a list or answers a question, nor the one that opened
/// the panel.
fn enter_is_ok(ui: &egui::Ui) -> bool {
    let id = egui::Id::new("pm_typing");
    let ctx = ui.ctx();
    // (A field lets go of the keyboard with that very Enter: what had it in
    // the frame before counts.)
    let now = ctx.memory(|m| m.focused().is_some() || m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx);
    let frame = ctx.cumulative_pass_nr();
    let was = ctx.data_mut(|d| {
        let was = d.get_temp::<(u64, bool)>(id);
        d.insert_temp(id, (frame, now));
        was
    });
    let pressed = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, repeat: false, .. })));
    pressed && !now && was.is_some_and(|(f, typing)| !typing && f + 2 >= frame)
}

pub(crate) fn property_manager(ui: &mut egui::Ui, cad: &mut Cad) {
    let mut pm = cad.pm.clone().unwrap();
    let before = (pm.draft.clone(), pm.scope.clone());
    let mut hot: Option<Sel> = None;
    let before_focus = pm.focus;
    let icon = match pm.cmd {
        CadCmd::ExtrudeBoss => Icon::Extrude,
        CadCmd::ExtrudeCut => Icon::Cut,
        CadCmd::RevolveBoss => Icon::Revolve,
        CadCmd::RevolveCut => Icon::RevolveCut,
        CadCmd::Fillet => Icon::Fillet,
        CadCmd::Chamfer => Icon::Chamfer,
        CadCmd::Shell => Icon::Shell,
        CadCmd::Split => Icon::Split,
        CadCmd::Helix => Icon::Helix,
        CadCmd::SweepBoss => Icon::Sweep,
        CadCmd::SweepCut => Icon::SweepCut,
        CadCmd::LoftBoss => Icon::Loft,
        CadCmd::LoftCut => Icon::LoftCut,
        CadCmd::CopyBody => Icon::CopyBody,
        CadCmd::HoleWizard => Icon::Hole,
        CadCmd::Mirror => Icon::Mirror,
        CadCmd::LinearPattern => Icon::LinearPattern,
        CadCmd::CircularPattern => Icon::CircularPattern,
        CadCmd::RefPlane => Icon::Plane,
        CadCmd::Extra(k) => extra_icon(k),
    };
    let title = match pm.editing {
        Some(id) => cad.feature_name(id),
        None => pm.cmd.title().to_string(),
    };
    let (mut ok, cancel) = pm_header(ui, &title, icon);
    ok |= enter_is_ok(ui);
    // The preview being worked out on another thread: the panel says so,
    // beside OK and Cancel where there is room. (In a row of its own it would
    // move the fields away from under the cursor.)
    if let Some(since) = cad.previewing {
        let row = ui.min_rect();
        let free = ERect::from_min_max(pos2(row.left() + 76.0, row.bottom() - 25.0), pos2(ui.max_rect().right() - 8.0, row.bottom() + 1.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(free).id_salt("previewing"));
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0));
            let s = since.elapsed().as_secs();
            ui.label(egui::RichText::new(if s >= 2 { format!("Calculating the preview… {}", duration(s)) } else { "Calculating the preview…".to_string() }).size(11.5));
        });
        busy_bar(&mut ui, free.width(), 3.0);
    }
    // A plane says itself what is missing.
    let says = matches!(pm.draft, FeatureKind::Extra(mendy_document::extra::Extra::PlaneThrough { .. })) && crate::extra_ui::plane_state(cad, &pm.draft).is_some_and(|r| r.is_err());
    if let Some(e) = pm.error.as_ref().filter(|_| !says) {
        egui::Frame::new().fill(Color32::from_rgb(255, 235, 235)).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(format!("(!) {e}")).color(Color32::from_rgb(170, 0, 0)));
        });
    }
    ui.add_space(4.0);
    let names = |cad: &Cad, ids: &[FeatureId]| ids.iter().map(|i| cad.feature_name(*i)).collect::<Vec<_>>();
    let axis_name = |a: &AxisRef| match a {
        AxisRef::Std(StdAxis::X) => "X axis".to_string(),
        AxisRef::Std(StdAxis::Y) => "Y axis".to_string(),
        AxisRef::Std(StdAxis::Z) => "Z axis".to_string(),
        AxisRef::Edge(_) => "Edge<1>".to_string(),
        AxisRef::Face(_) => "Face<1> (axis)".to_string(),
        AxisRef::Feature(_) => "Axis<1>".to_string(),
        AxisRef::Sketch(_, e) => format!("Line{} of a sketch", e + 1),
    };
    crate::field_eq::enter(&mut pm.draft, &pm.links);
    match &mut pm.draft {
        FeatureKind::Extrude { sketch, cut, params } => {
            params.offset_as_end();
            group_opt(ui, "From", |ui| {
                let mut kind = params.from_kind();
                let was = kind;
                let name = |k: FromKind| match k {
                    FromKind::SketchPlane => "Sketch Plane",
                    FromKind::Surface => "Surface/Face/Plane",
                    FromKind::Vertex => "Vertex",
                    FromKind::Offset => "Offset",
                };
                field_row(ui, |ui| {
                    combo(ui, "from", name(kind), |ui| {
                        for k in [FromKind::SketchPlane, FromKind::Surface, FromKind::Vertex, FromKind::Offset] {
                            ui.selectable_value(&mut kind, k, name(k));
                        }
                    });
                });
                if kind != was {
                    params.from_as = Some(kind);
                    params.from = None;
                    params.start_offset = if kind == FromKind::Offset { 10.0 } else { 0.0 };
                    pm.focus = if matches!(kind, FromKind::Surface | FromKind::Vertex) { PmFocus::From } else { PmFocus::Sketch };
                }
                match kind {
                    FromKind::SketchPlane => {}
                    FromKind::Offset => {
                        crate::field_eq::stands_for(&params.start_offset, 5);
                        num_field(ui, "Distance", &mut params.start_offset, 0.5, -1e6..=1e6, "mm");
                    }
                    FromKind::Surface | FromKind::Vertex => up_to_box(ui, cad, &mut params.from, &mut pm.focus, PmFocus::From, kind == FromKind::Vertex),
                }
            });
            group_opt(ui, "Direction 1", |ui| {
                ui.horizontal(|ui| {
                    if flip_button(ui).clicked() {
                        params.reverse = !params.reverse;
                    }
                    let mut end = params.end;
                    combo(ui, "end1", end.label(), |ui| {
                        use EndCondition::*;
                        for e in [Blind, ThroughAll, ThroughAllBoth, UpToNext, UpToVertex, UpToSurface, OffsetFromSurface, UpToBody, MidPlane] {
                            ui.selectable_value(&mut end, e, e.label());
                        }
                    });
                    params.set_end(end);
                });
                match params.end {
                    EndCondition::Blind | EndCondition::MidPlane => {
                        mm_field(ui, "D1", &mut params.depth, 0.001);
                    }
                    EndCondition::ThroughAll | EndCondition::ThroughAllBoth | EndCondition::UpToNext => {}
                    EndCondition::UpToBody => {
                        let items: Vec<String> = params.up_to.iter().filter_map(|t| if let UpTo::Body(m) = t { Some(body_label(cad, m)) } else { None }).collect();
                        if items.is_empty() && *sketch != NO_SKETCH {
                            pm.focus = PmFocus::UpTo;
                        }
                        let l = sel_list(ui, &items, pm.focus == PmFocus::UpTo, "Click a solid body");
                        if l.clicked {
                            pm.focus = PmFocus::UpTo;
                        }
                        if l.removed.is_some() {
                            params.up_to = None;
                        }
                    }
                    EndCondition::UpToSurface | EndCondition::OffsetFromSurface | EndCondition::UpToVertex => {
                        let surface = params.end.at_surface();
                        let items = match params.up_to {
                            Some(UpTo::Surface(p)) if surface => vec![plane_name(cad, &p)],
                            Some(UpTo::Vertex(..)) if !surface => vec!["Vertex<1>".to_string()],
                            _ => vec![],
                        };
                        // Ready to pick as soon as the condition is chosen.
                        if items.is_empty() && *sketch != NO_SKETCH {
                            pm.focus = PmFocus::UpTo;
                        }
                        let hint = if surface { SURFACE_HINT } else { "Click an edge near the vertex" };
                        let l = sel_list(ui, &items, pm.focus == PmFocus::UpTo, hint);
                        if l.clicked {
                            pm.focus = PmFocus::UpTo;
                        }
                        if l.removed.is_some() {
                            params.up_to = None;
                        }
                        // (Up To Surface has none: Offset From Surface is an
                        // end condition of its own.)
                        let mut off = !surface && params.up_to_offset != 0.0;
                        if !surface {
                            ui.checkbox(&mut off, "Offset distance");
                        }
                        if params.end == EndCondition::OffsetFromSurface {
                            mm_field(ui, "Offset", &mut params.up_to_offset, 0.0);
                            crate::choice::reverse(ui, &mut params.beyond[0], "Reverse offset");
                            ui.checkbox(&mut params.translate[0], "Translate surface").on_hover_text(TRANSLATE_HINT);
                        } else if off {
                            let mut d = params.up_to_offset.abs().max(0.001);
                            let mut beyond = params.up_to_offset < 0.0;
                            mm_field(ui, "Offset", &mut d, 0.001);
                            crate::choice::reverse(ui, &mut beyond, "Reverse offset");
                            params.up_to_offset = if beyond { -d } else { d };
                        } else {
                            params.up_to_offset = 0.0;
                        }
                    }
                }
                let mut draft = params.draft_deg != 0.0;
                let had = draft;
                ui.checkbox(&mut draft, "Draft");
                if draft != had {
                    params.draft_deg = if draft { 3.0 } else { 0.0 };
                }
                if draft {
                    num_field(ui, "Angle", &mut params.draft_deg, 0.2, 0.1..=80.0, "°");
                    ui.checkbox(&mut params.draft_outward, "Draft outward");
                }
                if *cut {
                    crate::choice::reverse(ui, &mut params.flip_side, "Flip side to cut");
                } else {
                    ui.checkbox(&mut params.merge, "Merge result");
                }
            });
            if !matches!(params.end, EndCondition::MidPlane | EndCondition::ThroughAllBoth) {
                let mut on = params.dir2.is_some();
                let (mut end2, mut depth2) = params.dir2.unwrap_or((EndCondition::Blind, 10.0));
                group_check(ui, "Direction 2", &mut on, |ui| {
                    field_row(ui, |ui| {
                        combo(ui, "end2", end2.label(), |ui| {
                            ui.selectable_value(&mut end2, EndCondition::Blind, "Blind");
                            ui.selectable_value(&mut end2, EndCondition::ThroughAll, "Through All");
                            ui.selectable_value(&mut end2, EndCondition::UpToVertex, "Up To Vertex");
                            ui.selectable_value(&mut end2, EndCondition::UpToSurface, "Up To Surface");
                            ui.selectable_value(&mut end2, EndCondition::OffsetFromSurface, "Offset From Surface");
                        });
                    });
                    if end2.at_surface() || end2 == EndCondition::UpToVertex {
                        up_to_list(ui, cad, &mut params.up_to2, &mut pm.focus, PmFocus::UpTo2, end2 == EndCondition::UpToVertex, SURFACE_HINT);
                    }
                    if end2 == EndCondition::Blind {
                        crate::field_eq::stands_for(&depth2, 2);
                        mm_field(ui, "D2", &mut depth2, 0.001);
                    }
                    if end2 == EndCondition::OffsetFromSurface {
                        crate::field_eq::stands_for(&depth2, 2);
                        mm_field(ui, "Offset", &mut depth2, 0.001);
                        crate::choice::reverse(ui, &mut params.beyond[1], "Reverse offset");
                        ui.checkbox(&mut params.translate[1], "Translate surface").on_hover_text(TRANSLATE_HINT);
                    } else {
                        (params.beyond[1], params.translate[1]) = (false, false);
                    }
                });
                params.dir2 = on.then_some((end2, depth2));
            }
            let mut thin_on = params.thin.is_some();
            let mut thin = params.thin.unwrap_or(Thin { thickness: 2.0, mid_plane: false, reverse: false });
            group_check(ui, "Thin Feature", &mut thin_on, |ui| {
                ui.horizontal(|ui| {
                    if flip_button(ui).clicked() {
                        thin.reverse = !thin.reverse;
                    }
                    combo(ui, "thin_type", if thin.mid_plane { "Mid-Plane" } else { "One-Direction" }, |ui| {
                        ui.selectable_value(&mut thin.mid_plane, false, "One-Direction");
                        ui.selectable_value(&mut thin.mid_plane, true, "Mid-Plane");
                    });
                });
                crate::field_eq::stands_for(&thin.thickness, 4);
                mm_field(ui, "Thickness", &mut thin.thickness, 0.01);
                if !*cut {
                    let mut on = params.cap.is_some();
                    ui.checkbox(&mut on, "Cap ends").on_hover_text("Closes both ends of the wall, for a hollow part");
                    let mut t = params.cap.unwrap_or(thin.thickness);
                    if on {
                        mm_field(ui, "Cap Thickness", &mut t, 0.01);
                    }
                    params.cap = on.then_some(t);
                }
            });
            params.thin = thin_on.then_some(thin);
            if !thin_on {
                params.cap = None;
            }
            contours_box(ui, cad, &mut pm.focus, sketch, &mut params.contours);
        }
        FeatureKind::Revolve { sketch, angle_deg, reverse, mid_plane, axis, edge_axis, more, .. } => {
            group_opt(ui, "Axis of Revolution", |ui| {
                let centerline = cad.doc.sketch(*sketch).and_then(|s| s.first_centerline());
                let axis_txt = match (&*edge_axis, *axis, centerline) {
                    (Some(a), _, _) => vec![axis_name(a)],
                    (None, Some(e), _) => vec![format!("Line{}", e + 1)],
                    (None, None, Some(e)) => vec![format!("Line{} (centerline)", e + 1)],
                    _ => vec![],
                };
                let l = sel_list(ui, &axis_txt, pm.focus == PmFocus::Axis, "Select a centerline, a line or a model edge");
                if l.clicked {
                    pm.focus = PmFocus::Axis;
                }
                if l.removed.is_some() {
                    *axis = None;
                    *edge_axis = None;
                    pm.focus = PmFocus::Axis;
                }
            });
            group_opt(ui, "Direction 1", |ui| {
                ui.horizontal(|ui| {
                    if flip_button(ui).clicked() {
                        *reverse = !*reverse;
                    }
                    revolve_type(ui, 0, more, Some(&mut *mid_plane));
                });
                if *mid_plane || more.ends[0] == RevolveEnd::Blind {
                    num_field(ui, "Angle", angle_deg, 1.0, 0.1..=360.0, "°");
                } else {
                    let vertex = more.ends[0] == RevolveEnd::UpToVertex;
                    up_to_box(ui, cad, &mut more.up_to[0], &mut pm.focus, PmFocus::UpTo, vertex);
                }
            });
            // Direction 2: an angle the other way (not with Mid-Plane).
            if !*mid_plane {
                let mut on = more.angle2_deg.is_some();
                let mut a2 = more.angle2_deg.unwrap_or(30.0);
                group_check(ui, "Direction 2", &mut on, |ui| {
                    ui.horizontal(|ui| revolve_type(ui, 1, more, None));
                    if more.ends[1] == RevolveEnd::Blind {
                        num_field(ui, "Angle", &mut a2, 1.0, 0.1..=360.0, "°");
                    } else {
                        let vertex = more.ends[1] == RevolveEnd::UpToVertex;
                        up_to_box(ui, cad, &mut more.up_to[1], &mut pm.focus, PmFocus::UpTo2, vertex);
                    }
                });
                more.angle2_deg = on.then_some(a2.min(360.0 - angle_deg.min(359.9)));
            }
            let mut thin_on = more.thin.is_some();
            let mut thin = more.thin.unwrap_or(Thin { thickness: 2.0, mid_plane: false, reverse: false });
            group_check(ui, "Thin Feature", &mut thin_on, |ui| {
                ui.horizontal(|ui| {
                    if flip_button(ui).clicked() {
                        thin.reverse = !thin.reverse;
                    }
                    combo(ui, "revolve_thin_type", if thin.mid_plane { "Mid-Plane" } else { "One-Direction" }, |ui| {
                        ui.selectable_value(&mut thin.mid_plane, false, "One-Direction");
                        ui.selectable_value(&mut thin.mid_plane, true, "Mid-Plane");
                    });
                });
                mm_field(ui, "Thickness", &mut thin.thickness, 0.01);
            });
            more.thin = thin_on.then_some(thin);
            contours_box(ui, cad, &mut pm.focus, sketch, &mut more.contours);
        }
        FeatureKind::Fillet { radius, edges, faces, more } => {
            // Fillet Type: Constant Size, Variable Size, Face Fillet, Full
            // Round Fillet; and Multiple Radius.
            let was = (more.kind, more.end_radius.is_some());
            let mut ty = was;
            group_opt(ui, "Fillet Type", |ui| {
                choices(ui, &mut ty, &[
                    ((FilletKind::Constant, false), Pic::FilletConstant, "Constant Size", ""),
                    ((FilletKind::Constant, true), Pic::FilletVariable, "Variable Size", ""),
                    ((FilletKind::Face, false), Pic::FilletFace, "Face Fillet", ""),
                    ((FilletKind::FullRound, false), Pic::FilletRound, "Full Round Fillet", ""),
                ]);
            });
            if ty != was {
                more.kind = ty.0;
                more.end_radius = ty.1.then_some(*radius * 2.0);
                if ty.0 != was.0 {
                    // Edges mean nothing to the face types, nor faces of one
                    // to the other.
                    edges.clear();
                    faces.clear();
                    more.faces2.clear();
                    more.center.clear();
                    more.radii.clear();
                    pm.focus = if ty.0.is_constant() { PmFocus::Edges } else { PmFocus::FaceSet(0) };
                }
            }
            if !more.kind.is_constant() {
                let full = more.kind == FilletKind::FullRound;
                let boxes: [(u8, &str, &str); 3] = if full {
                    [(0, "Side Face Set 1", "Faces on one side"), (2, "Center Face Set", "The faces to round over"), (1, "Side Face Set 2", "Faces on the other side")]
                } else {
                    [(0, "Face Set 1", "Faces of the first set"), (1, "Face Set 2", "Faces of the second set"), (9, "", "")]
                };
                for (n, title, hint) in boxes.into_iter().filter(|b| b.0 != 9) {
                    let set = match n {
                        0 => &mut *faces,
                        1 => &mut more.faces2,
                        _ => &mut more.center,
                    };
                    group_opt(ui, title, |ui| {
                        let items: Vec<String> = (0..set.len()).map(|i| format!("Face<{}>", i + 1)).collect();
                        let l = sel_list(ui, &items, pm.focus == PmFocus::FaceSet(n), hint);
                        if l.clicked {
                            pm.focus = PmFocus::FaceSet(n);
                        }
                        if let Some(f) = l.hot.and_then(|i| set.get(i)).and_then(|f| crate::scene::find_face(cad, f)) {
                            hot = Some(Sel::Face(f));
                        }
                        if let Some(r) = l.removed {
                            r.from(set);
                        }
                    });
                }
                if !full {
                    group_opt(ui, "Fillet Parameters", |ui| {
                        mm_field(ui, "Radius", radius, 0.001);
                    });
                } else {
                    ui.label(egui::RichText::new("The radius is half the distance between the side faces.").size(11.5).weak());
                }
                if matches!(pm.focus, PmFocus::Edges | PmFocus::Faces) {
                    pm.focus = PmFocus::FaceSet(0);
                }
            } else {
                hot = edge_items(ui, cad, "Items To Fillet", edges, faces, pm.focus != PmFocus::Scope);
            group_opt(ui, "Fillet Parameters", |ui| {
                if let Some(end) = &mut more.end_radius {
                    mm_field(ui, "Start radius", radius, 0.001);
                    mm_field(ui, "End radius", end, 0.001);
                } else {
                    mm_field(ui, "Radius", radius, 0.001);
                }
                let mut multiple = !more.radii.is_empty();
                ui.checkbox(&mut multiple, "Multiple radius fillet").on_hover_text("A radius of its own for each edge");
                if multiple {
                    more.radii.resize(edges.len(), *radius);
                    for (i, r) in more.radii.iter_mut().enumerate() {
                        mm_field(ui, &format!("Edge<{}>", i + 1), r, 0.001);
                    }
                } else {
                    more.radii.clear();
                }
            });
            }
        }
        FeatureKind::Chamfer { distance, edges, faces, more } => {
            // SolidWorks' Chamfer types.
            // On rows of their own, so that none is cut off in a narrow
            // PropertyManager.
            let was = more.kind;
            group_opt(ui, "Chamfer Type", |ui| {
                choices(ui, &mut more.kind, &[
                    (ChamferKind::AngleDistance, Pic::ChamferAngle, "Angle Distance", ""),
                    (ChamferKind::DistanceDistance, Pic::ChamferTwo, "Distance Distance", ""),
                    (ChamferKind::Distance, Pic::ChamferEqual, "Equal Distance", ""),
                    (ChamferKind::Vertex, Pic::ChamferVertex, "Vertex", "Cuts off the corner where three edges meet."),
                ]);
            });
            if more.kind != was {
                // An angle is not a distance, nor the other way round.
                (more.second, more.third) = (0.0, 0.0);
            }
            if more.kind == ChamferKind::Vertex {
                group_opt(ui, "Items To Chamfer", |ui| {
                    let items: Vec<String> = more.vertex.iter().map(|_| "Vertex<1>".to_string()).collect();
                    if sel_list(ui, &items, pm.focus != PmFocus::Scope, "Click an edge near the vertex").removed.is_some() {
                        more.vertex = None;
                    }
                });
            } else {
                hot = edge_items(ui, cad, "Items To Chamfer", edges, faces, pm.focus != PmFocus::Scope);
            }
            group_opt(ui, "Chamfer Parameters", |ui| {
                match more.kind {
                    ChamferKind::Distance => {
                        mm_field(ui, "Distance", distance, 0.001);
                    }
                    ChamferKind::AngleDistance => {
                        if more.second <= 0.0 {
                            more.second = 45.0;
                        }
                        mm_field(ui, "Distance", distance, 0.001);
                        num_field(ui, "Angle", &mut more.second, 1.0, 0.5..=89.5, "°");
                    }
                    ChamferKind::DistanceDistance => {
                        if more.second <= 0.0 {
                            more.second = *distance;
                        }
                        mm_field(ui, "Distance 1", distance, 0.001);
                        mm_field(ui, "Distance 2", &mut more.second, 0.001);
                    }
                    ChamferKind::Vertex => {
                        let id = egui::Id::new("vertex_equal");
                        let mut equal = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(more.second <= 0.0 && more.third <= 0.0);
                        ui.checkbox(&mut equal, "Equal distance");
                        ui.ctx().data_mut(|d| d.insert_temp(id, equal));
                        mm_field(ui, "Distance 1", distance, 0.001);
                        if equal {
                            (more.second, more.third) = (0.0, 0.0);
                        } else {
                            for d in [&mut more.second, &mut more.third] {
                                if *d <= 0.0 {
                                    *d = *distance;
                                }
                            }
                            mm_field(ui, "Distance 2", &mut more.second, 0.001);
                            mm_field(ui, "Distance 3", &mut more.third, 0.001);
                        }
                    }
                }
                if !matches!(more.kind, ChamferKind::Distance | ChamferKind::Vertex) {
                    crate::choice::reverse(ui, &mut more.flip, "Flip direction");
                }
            });
        }
        FeatureKind::Extra(e @ mendy_document::extra::Extra::Sketch3d { .. }) => crate::sketch3d::panel(ui, &mut cad.s3, e),
        FeatureKind::Extra(e) => hot = crate::extra_ui::panel(ui, cad, e, &mut pm.focus),
        FeatureKind::Shell { thickness, faces, outward, thick } => {
            group_opt(ui, "Parameters", |ui| {
                mm_field(ui, "Thickness", thickness, 0.001);
                ui.checkbox(outward, "Shell outward");
                let items: Vec<String> = (0..faces.len()).map(|i| format!("Face<{}>", i + 1)).collect();
                ui.label("Faces to Remove");
                let l = sel_list(ui, &items, pm.focus != PmFocus::Thick, "Select faces to remove (optional)");
                if l.clicked {
                    pm.focus = PmFocus::Faces;
                }
                hot = l.hot.and_then(|i| faces.get(i)).and_then(|f| crate::scene::find_face(cad, f)).map(Sel::Face);
                if let Some(r) = l.removed {
                    r.from(faces);
                }
            });
            group_opt(ui, "Multi-thickness Settings", |ui| {
                let items: Vec<String> = thick.iter().enumerate().map(|(i, t)| format!("Face<{}>  {}", i + 1, crate::units::len(t.1))).collect();
                let l = sel_list(ui, &items, pm.focus == PmFocus::Thick, "Faces whose wall has a thickness of its own");
                if l.clicked {
                    pm.focus = PmFocus::Thick;
                }
                if let Some(f) = l.hot.and_then(|i| thick.get(i)).and_then(|f| crate::scene::find_face(cad, &f.0)) {
                    hot = Some(Sel::Face(f));
                }
                if let Some(r) = l.removed {
                    r.from(thick);
                }
                for (i, t) in thick.iter_mut().enumerate() {
                    mm_field(ui, &format!("Face<{}>", i + 1), &mut t.1, 0.001);
                }
            });
        }
        FeatureKind::Helix { sketch, pitch, revolutions, start_deg, reverse, clockwise } => {
            group_opt(ui, "Sketch", |ui| {
                let items = if *sketch == NO_SKETCH { vec![] } else { vec![cad.feature_name(*sketch)] };
                sel_box(ui, &items, true, "Select a sketch holding one circle");
            });
            group_opt(ui, "Parameters", |ui| {
                // Defined By: the third of the three follows from the others.
                let id = egui::Id::new("helix_defined_by");
                let mut by = ui.ctx().data(|d| d.get_temp::<u8>(id)).unwrap_or(0);
                let names = ["Pitch and Revolution", "Height and Revolution", "Height and Pitch"];
                field_row(ui, |ui| {
                    combo(ui, "helix_by", names[by as usize], |ui| {
                        for (i, n) in names.into_iter().enumerate() {
                            ui.selectable_value(&mut by, i as u8, n);
                        }
                    });
                });
                ui.ctx().data_mut(|d| d.insert_temp(id, by));
                let mut height = *pitch * *revolutions;
                if by != 0 && num_field(ui, "Height", &mut height, 0.5, 0.001..=1e6, "mm") {
                    if by == 1 { *pitch = height / revolutions.max(1e-9) } else { *revolutions = height / pitch.max(1e-9) }
                }
                if by != 1 && num_field(ui, "Pitch", pitch, 0.1, 0.001..=1e5, "mm") && by == 2 {
                    *revolutions = height / pitch.max(1e-9);
                }
                if by != 2 && num_field(ui, "Revolutions", revolutions, 0.1, 0.01..=1000.0, "") && by == 1 {
                    *pitch = height / revolutions.max(1e-9);
                }
                num_field(ui, "Start angle", start_deg, 1.0, -360.0..=360.0, "°");
                ui.label(match by {
                    0 => format!("Height: {}", crate::units::len(*pitch * *revolutions)),
                    1 => format!("Pitch: {}", crate::units::len(*pitch)),
                    _ => format!("Revolutions: {}", crate::scene::fmt_num(*revolutions)),
                });
                crate::choice::reverse(ui, reverse, "Reverse direction");
                choices(ui, clockwise, &[
                    (true, Pic::Clockwise, "Clockwise", ""),
                    (false, Pic::Counter, "Counterclockwise", ""),
                ]);
            });
        }
        FeatureKind::Sweep { profile, path, more, .. } => {
            let one = |id: FeatureId| if id == NO_SKETCH { vec![] } else { vec![cad.feature_name(id)] };
            group_opt(ui, "Profile and Path", |ui| {
                let mut round = more.circle.is_some();
                let was = round;
                choices(ui, &mut round, &[
                    (false, Pic::ProfileSketch, "Sketch Profile", ""),
                    (true, Pic::ProfileCircle, "Circular Profile", ""),
                ]);
                if round != was {
                    more.circle = round.then_some(5.0);
                    pm.focus = if round && *path == NO_SKETCH { PmFocus::Path } else if round { pm.focus } else { PmFocus::Profile };
                }
                if !round {
                    let l = sel_list(ui, &one(*profile), pm.focus == PmFocus::Profile, "Profile: a closed sketch");
                    if l.clicked || l.removed.is_some() {
                        pm.focus = PmFocus::Profile;
                    }
                    if l.removed.is_some() {
                        *profile = NO_SKETCH;
                    }
                }
                let l = sel_list(ui, &one(*path), pm.focus == PmFocus::Path, "Path: a sketch, a curve or a helix");
                if l.clicked || l.removed.is_some() {
                    pm.focus = PmFocus::Path;
                }
                if l.removed.is_some() {
                    *path = NO_SKETCH;
                }
                if let Some(d) = &mut more.circle {
                    mm_field(ui, "Diameter", d, 0.001);
                }
            });
            group_opt(ui, "Guide Curves", |ui| {
                let items: Vec<String> = more.guides.iter().map(|g| cad.feature_name(*g)).collect();
                let l = sel_list(ui, &items, pm.focus == PmFocus::Guides, "One or two curves that touch the profile (optional)");
                if l.clicked {
                    pm.focus = PmFocus::Guides;
                }
                if let Some(r) = l.removed {
                    r.from(&mut more.guides);
                }
            });
            group_opt(ui, "Orientation and Twist", |ui| {
                let guided = !more.guides.is_empty();
                ui.label("Profile Orientation");
                ui.add_enabled_ui(!guided && more.twist_deg == 0.0, |ui| {
                    choices(ui, &mut more.keep_normal, &[
                        (false, Pic::PathFollow, "Follow Path", ""),
                        (true, Pic::PathConstant, "Keep Normal Constant", "Every section stays parallel to the first one."),
                    ]);
                });
                ui.label("Profile Twist");
                let id = egui::Id::new("sweep_twist_by");
                let mut on = more.twist_deg != 0.0 || ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
                ui.radio_value(&mut on, false, "None");
                ui.radio_value(&mut on, true, "Specify Twist Value");
                ui.ctx().data_mut(|d| d.insert_temp(id, on));
                if on {
                    more.keep_normal = false;
                    num_field(ui, "Twist Angle", &mut more.twist_deg, 1.0, -7200.0..=7200.0, "°");
                } else {
                    more.twist_deg = 0.0;
                }
            });
            let mut thin_on = more.thin.is_some();
            let mut thin = more.thin.unwrap_or(Thin { thickness: 1.0, mid_plane: false, reverse: false });
            group_check(ui, "Thin Feature", &mut thin_on, |ui| {
                ui.horizontal(|ui| {
                    if flip_button(ui).clicked() {
                        thin.reverse = !thin.reverse;
                    }
                    combo(ui, "sweep_thin_type", if thin.mid_plane { "Mid-Plane" } else { "One-Direction" }, |ui| {
                        ui.selectable_value(&mut thin.mid_plane, false, "One-Direction");
                        ui.selectable_value(&mut thin.mid_plane, true, "Mid-Plane");
                    });
                });
                mm_field(ui, "Thickness", &mut thin.thickness, 0.01);
            });
            more.thin = thin_on.then_some(thin);
        }
        FeatureKind::Loft { sketches, ruled, more, .. } => {
            group_opt(ui, "Profiles", |ui| {
                let items: Vec<String> = sketches.iter().map(|id| cad.feature_name(*id)).collect();
                let l = sel_list(ui, &items, pm.focus == PmFocus::Sections, "Select closed sketches, in order");
                if l.clicked {
                    pm.focus = PmFocus::Sections;
                }
                if let Some(r) = l.removed {
                    r.from(sketches);
                }
                let last = sketches.len();
                ui.horizontal(|ui| {
                    if ui.add_enabled(last > 1, egui::Button::new("Reverse order")).clicked() {
                        sketches.reverse();
                    }
                    if ui.add_enabled(last > 0, egui::Button::new("Clear")).clicked() {
                        sketches.clear();
                    }
                });
            });
            group_opt(ui, "Start/End Constraints", |ui| {
                use mendy_document::LoftEndKind;
                let name = |k: LoftEndKind| match k {
                    LoftEndKind::None => "None",
                    LoftEndKind::DirectionVector => "Direction Vector",
                    LoftEndKind::NormalToProfile => "Normal To Profile",
                    LoftEndKind::TangencyToFace => "Tangency To Face",
                };
                for (n, (which, end)) in [("Start constraint", &mut more.start), ("End constraint", &mut more.end)].into_iter().enumerate() {
                    ui.label(which);
                    let was = end.kind;
                    combo(ui, which, name(end.kind), |ui| {
                        for k in [LoftEndKind::None, LoftEndKind::DirectionVector, LoftEndKind::NormalToProfile, LoftEndKind::TangencyToFace] {
                            ui.selectable_value(&mut end.kind, k, name(k));
                        }
                    });
                    let mine = PmFocus::LoftDir(n as u8);
                    if end.kind != was {
                        pm.focus = if end.kind == LoftEndKind::DirectionVector { mine } else { PmFocus::Sections };
                    }
                    if end.kind == LoftEndKind::DirectionVector {
                        let items: Vec<String> = end.along.iter().map(|a| crate::extra_ui::axis_name(cad, a)).collect();
                        let l = sel_list(ui, &items, pm.focus == mine, "Click an edge, an axis, a sketch line or a round face");
                        if l.clicked || l.removed.is_some() {
                            pm.focus = mine;
                        }
                        if l.removed.is_some() {
                            end.along = None;
                        }
                    }
                    if matches!(end.kind, LoftEndKind::DirectionVector | LoftEndKind::NormalToProfile) {
                        num_field(ui, "Draft angle", &mut end.draft_deg, 1.0, -85.0..=85.0, "°");
                    }
                    if end.kind != LoftEndKind::None {
                        num_field(ui, "Tangent length", &mut end.length, 0.01, 0.0..=10.0, "");
                    }
                }
            });
            group_opt(ui, "Guide Curves", |ui| {
                let items: Vec<String> = more.guides.iter().map(|id| cad.feature_name(*id)).collect();
                let l = sel_list(ui, &items, pm.focus == PmFocus::Guides, "Select curves that touch every profile");
                if l.clicked || l.removed.is_some() {
                    pm.focus = PmFocus::Guides;
                }
                if let Some(r) = l.removed {
                    r.from(&mut more.guides);
                }
            });
            group_opt(ui, "Centerline Parameters", |ui| {
                let items: Vec<String> = more.centerline.iter().map(|id| cad.feature_name(*id)).collect();
                let l = sel_list(ui, &items, pm.focus == PmFocus::Centerline, "Select a centerline");
                if l.clicked || l.removed.is_some() {
                    pm.focus = PmFocus::Centerline;
                }
                if l.removed.is_some() {
                    more.centerline = None;
                }
            });
            let mut on = more.thin.is_some();
            group_check(ui, "Thin Feature", &mut on, |ui| {
                let thin = more.thin.get_or_insert_with(Default::default);
                mm_field(ui, "Thickness", &mut thin.thickness, 0.001);
                crate::choice::reverse(ui, &mut thin.outward, "Reverse Direction");
                ui.checkbox(&mut thin.cap_ends, "Cap ends");
            });
            if on != more.thin.is_some() {
                more.thin = if on { Some(Default::default()) } else { None };
            }
            group_opt(ui, "Options", |ui| {
                ui.checkbox(ruled, "Straight between profiles");
                ui.checkbox(&mut more.closed, "Close loft").on_hover_text("Goes on from the last profile to the first: three profiles or more, round in a ring.");
            });
        }
        FeatureKind::CopyBody { bodies, copy, count, delta, origin, angles_deg } => {
            group_opt(ui, "Bodies to Move/Copy", |ui| {
                let items: Vec<String> = bodies.iter().map(|m| cad.find_body(m).map(|b| cad.body_name(b)).unwrap_or_else(|| "(missing body)".to_string())).collect();
                let l = sel_list(ui, &items, true, "Click bodies in the graphics area, or under Solid Bodies in the tree");
                hot = l.hot.and_then(|i| bodies.get(i)).and_then(|m| cad.find_body(m)).map(Sel::Body);
                if let Some(r) = l.removed {
                    r.from(bodies);
                }
                if !bodies.is_empty() && ui.small_button("Clear Selections").clicked() {
                    bodies.clear();
                }
                ui.checkbox(copy, "Copy");
                if *copy {
                    let mut n = *count as f64;
                    if num_field_of(ui, "Copies", &mut n, count as *const u32 as usize, 0.1, 1.0..=500.0, "") {
                        *count = n.round() as u32;
                    }
                }
            });
            group_opt(ui, "Translate", |ui| {
                num_field(ui, "ΔX", &mut delta.x, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "ΔY", &mut delta.y, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "ΔZ", &mut delta.z, 0.5, -1e6..=1e6, "mm");
            });
            group_opt(ui, "Rotate", |ui| {
                num_field(ui, "Angle X", &mut angles_deg.x, 1.0, -360.0..=360.0, "°");
                num_field(ui, "Angle Y", &mut angles_deg.y, 1.0, -360.0..=360.0, "°");
                num_field(ui, "Angle Z", &mut angles_deg.z, 1.0, -360.0..=360.0, "°");
                num_field(ui, "Origin X", &mut origin.x, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "Origin Y", &mut origin.y, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "Origin Z", &mut origin.z, 0.5, -1e6..=1e6, "mm");
            });
        }
        FeatureKind::Split { tool, remove, marks } => {
            group_opt(ui, "Trim Tools", |ui| {
                let items = match tool {
                    SplitTool::Sketch(NO_SKETCH) => vec![],
                    SplitTool::Sketch(s) => vec![cad.feature_name(*s)],
                    SplitTool::Plane(p) => vec![plane_name(cad, p)],
                };
                sel_box(ui, &items, true, "Select a sketch, plane or planar face");
            });
            group_opt(ui, "Resulting Bodies (checked = keep)", |ui| {
                if cad.split_pieces.is_empty() {
                    ui.label(egui::RichText::new("Nothing is split yet.").weak());
                }
                for (i, (_, volume)) in cad.split_pieces.iter().enumerate() {
                    let mut keep = !remove.contains(&i);
                    if ui.checkbox(&mut keep, format!("{}:  {}", i + 1, crate::units::now().volume(*volume))).changed() {
                        remove.retain(|x| *x != i);
                        if !keep {
                            remove.push(i);
                        }
                        // (Noted anew once it is built.)
                        marks.clear();
                    }
                }
            });
        }
        FeatureKind::Hole { sketch, params } => {
            // Two tabs, as in SolidWorks: the hole first, then where it goes.
            let positions = pm.focus == PmFocus::HoleFace;
            if let Some(go) = hole_tabs(ui, positions) {
                pm.focus = if go { PmFocus::HoleFace } else { PmFocus::Idle };
            }
            if !positions {
                hole_type_ui(ui, params);
            } else {
                group_opt(ui, "Hole Position", |ui| {
                    if *sketch == NO_SKETCH {
                        sel_box(ui, &[], true, "Select a planar face to place the holes on");
                        ui.add(egui::Label::new("Then click to place hole centers, dimension them, and click OK.").wrap());
                    } else {
                        ui.label(format!("Positions sketch: {}", cad.feature_name(*sketch)));
                        if ui.button("Edit hole positions").clicked() {
                            let s = *sketch;
                            cad.pm = None;
                            commands::edit_sketch(cad, s);
                            return;
                        }
                    }
                });
            }
        }
        FeatureKind::Mirror { features, plane, bodies, more, .. } => {
            group_opt(ui, "Mirror Face/Plane", |ui| {
                if sel_box(ui, &[plane_name(cad, plane)], pm.focus == PmFocus::Plane, "").clicked() {
                    pm.focus = PmFocus::Plane;
                }
            });
            group_opt(ui, "Secondary Mirror Face/Plane", |ui| {
                let items: Vec<String> = more.second.iter().map(|p| plane_name(cad, p)).collect();
                let l = sel_list(ui, &items, pm.focus == PmFocus::Plane2, "A second plane or flat face (optional)");
                if l.clicked {
                    pm.focus = PmFocus::Plane2;
                }
                if l.removed.is_some() {
                    more.second = None;
                }
                if more.second.is_some() {
                    ui.checkbox(&mut more.seed_only, "Mirror seed only").on_hover_text("The second plane mirrors the seed alone, not what the first plane made.");
                }
            });
            group_opt(ui, "Features to Mirror", |ui| {
                let l = sel_list(ui, &names(cad, features), pm.focus == PmFocus::Features, "Pick features in the FeatureManager tree");
                if l.clicked {
                    pm.focus = PmFocus::Features;
                }
                if let Some(r) = l.removed {
                    r.from(features);
                }
            });
            let hint = if features.is_empty() { "Click solid bodies (none = all of them)" } else { "Click solid bodies in the graphics area" };
            bodies_box(ui, cad, "Bodies to Mirror", bodies, &mut pm.focus, &mut hot, hint);
        }
        FeatureKind::LinearPattern { features, dir, reverse, spacing, count, dir2, more } => {
            let PatternMore { skip, bodies, seed_only, reach: [reach1, reach2], solve, visual, vary, grow, dims, .. } = more;
            group_opt(ui, "Direction 1", |ui| {
                if sel_box(ui, &[axis_name(dir)], pm.focus == PmFocus::Axis, "").clicked() {
                    pm.focus = PmFocus::Axis;
                }
                ui.horizontal(|ui| {
                    for (a, l) in [(StdAxis::X, "X"), (StdAxis::Y, "Y"), (StdAxis::Z, "Z")] {
                        if ui.small_button(l).clicked() {
                            *dir = AxisRef::Std(a);
                        }
                    }
                    if flip_button(ui).clicked() {
                        *reverse = !*reverse;
                    }
                });
                reach_ui(ui, cad, reach1, spacing, count, &mut pm.focus, 0);
            });
            let mut on = dir2.is_some();
            let mut two = dir2.unwrap_or((AxisRef::Std(StdAxis::Z), false, 20.0, 2));
            group_check(ui, "Direction 2", &mut on, |ui| {
                let (a2, rev2, sp2, c2) = (&mut two.0, &mut two.1, &mut two.2, &mut two.3);
                if sel_box(ui, &[axis_name(a2)], pm.focus == PmFocus::Axis2, "").clicked() {
                    pm.focus = PmFocus::Axis2;
                }
                ui.horizontal(|ui| {
                    for (a, l) in [(StdAxis::X, "X"), (StdAxis::Y, "Y"), (StdAxis::Z, "Z")] {
                        if ui.small_button(l).clicked() {
                            *a2 = AxisRef::Std(a);
                        }
                    }
                    if flip_button(ui).clicked() {
                        *rev2 = !*rev2;
                    }
                });
                reach_ui(ui, cad, reach2, sp2, c2, &mut pm.focus, 1);
                ui.checkbox(seed_only, "Pattern seed only").on_hover_text("Direction 2 repeats the seed alone, not the instances of Direction 1.");
            });
            *dir2 = on.then_some(two);
            if !on {
                *reach2 = None;
                *seed_only = false;
            }
            group_opt(ui, "Features to Pattern", |ui| {
                let l = sel_list(ui, &names(cad, features), pm.focus == PmFocus::Features, "Pick features in the FeatureManager tree");
                if l.clicked {
                    pm.focus = PmFocus::Features;
                }
                if let Some(r) = l.removed {
                    r.from(features);
                }
            });
            bodies_box(ui, cad, "Bodies", bodies, &mut pm.focus, &mut hot, "Click solid bodies to pattern");
            let rows = dir2.as_ref().map_or(1, |d| d.3.max(1));
            skip_ui(ui, skip, (*count).max(1), rows);
            crate::pattern_ui::options(ui, cad, features, solve, visual, vary, false);
            crate::pattern_ui::vary(ui, cad, features, grow, dims, dir2.is_some(), false);
        }
        FeatureKind::CircularPattern { features, axis, reverse, angle_deg, count, equal_spacing, more } => {
            group_opt(ui, "Direction 1", |ui| {
                if sel_box(ui, &[axis_name(axis)], pm.focus == PmFocus::Axis, "").clicked() {
                    pm.focus = PmFocus::Axis;
                }
                ui.horizontal(|ui| {
                    for (a, l) in [(StdAxis::X, "X"), (StdAxis::Y, "Y"), (StdAxis::Z, "Z")] {
                        if ui.small_button(l).clicked() {
                            *axis = AxisRef::Std(a);
                        }
                    }
                    if flip_button(ui).clicked() {
                        *reverse = !*reverse;
                    }
                });
                num_field(ui, "Angle", angle_deg, 1.0, 0.1..=360.0, "°");
                count_field(ui, "Instances", count);
                ui.checkbox(equal_spacing, "Equal spacing");
            });
            let PatternMore { skip, bodies, round2, solve, visual, vary, grow, dims, .. } = more;
            let mut on = round2.is_some();
            let mut r = round2.clone().unwrap_or(Round2 { angle_deg: *angle_deg, count: *count, equal_spacing: *equal_spacing, symmetric: false });
            group_check(ui, "Direction 2", &mut on, |ui| {
                ui.checkbox(&mut r.symmetric, "Symmetric").on_hover_text("As Direction 1, the other way round.");
                if !r.symmetric {
                    num_field(ui, "Angle", &mut r.angle_deg, 1.0, 0.1..=360.0, "°");
                    count_field(ui, "Instances", &mut r.count);
                    ui.checkbox(&mut r.equal_spacing, "Equal spacing");
                }
            });
            *round2 = on.then_some(r);
            group_opt(ui, "Features to Pattern", |ui| {
                let l = sel_list(ui, &names(cad, features), pm.focus == PmFocus::Features, "Pick features in the FeatureManager tree");
                if l.clicked {
                    pm.focus = PmFocus::Features;
                }
                if let Some(r) = l.removed {
                    r.from(features);
                }
            });
            bodies_box(ui, cad, "Bodies", bodies, &mut pm.focus, &mut hot, "Click solid bodies to pattern");
            let (rows, cols) = match round2 {
                Some(r) if !r.symmetric => (2, (*count).max(r.count).max(1)),
                Some(_) => (2, (*count).max(1)),
                None => (1, (*count).max(1)),
            };
            skip_ui(ui, skip, cols, rows);
            crate::pattern_ui::options(ui, cad, features, solve, visual, vary, true);
            crate::pattern_ui::vary(ui, cad, features, grow, dims, false, true);
        }
        FeatureKind::RefPlane { base, offset, flip } => {
            group_opt(ui, "First Reference", |ui| {
                if sel_box(ui, &[plane_name(cad, base)], pm.focus == PmFocus::Plane, "").clicked() {
                    pm.focus = PmFocus::Plane;
                }
                mm_field(ui, "Offset distance", offset, 0.0);
                crate::choice::reverse(ui, flip, "Flip offset");
            });
        }
        FeatureKind::Sketch { .. } => {}
    }
    crate::field_eq::leave();
    if cad.pm.is_none() {
        return;
    }
    scope_panel(ui, cad, &mut pm, &mut hot);
    if (&pm.draft, &pm.scope) != (&before.0, &before.1) {
        pm.preview_dirty = true;
    }
    let _ = before_focus;
    cad.pm_hot = hot;
    // Keep any picks that happened elsewhere this frame.
    cad.pm = Some(pm);
    if ok {
        commands::ok_pm(cad);
    } else if cancel {
        commands::cancel_pm(cad);
    }
}

/// PropertyManager of Trim Entities.
fn trim_panel(ui: &mut egui::Ui, cad: &mut Cad, sess: &SketchSession) {
    use crate::state::TrimMode as T;
    let msg = match cad.trim_mode {
        T::Power => "Hold down the mouse button and drag across the entities to trim, or click them.",
        T::Corner => "Select two entities, on the parts to keep. They are trimmed or extended to their corner.",
        T::Inside if sess.ts.trim_bounds.len() < 2 => "Select two bounding entities.",
        T::Inside => "Select entities that cross both boundaries. What lies between is trimmed away.",
        T::Outside if sess.ts.trim_bounds.len() < 2 => "Select two bounding entities.",
        T::Outside => "Select entities that cross both boundaries. What lies outside is trimmed away.",
        T::Closest => "Select an entity: it is trimmed to the closest intersections. What will be removed is shown in red.",
    };
    group_opt(ui, "Message", |ui| {
        ui.add(egui::Label::new(msg).wrap());
    });
    group_opt(ui, "Options", |ui| {
        for (m, t) in [(T::Power, "Power trim"), (T::Corner, "Corner"), (T::Inside, "Trim away inside"), (T::Outside, "Trim away outside"), (T::Closest, "Trim to closest")] {
            let on = cad.trim_mode == m;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
            if let Some(s) = crate::icons::button_frame(r, on, resp.hovered()) {
                ui.painter().add(s);
            }
            trim_icon(ui.painter(), ERect::from_center_size(pos2(r.left() + 18.0, r.center().y), egui::Vec2::splat(22.0)), m);
            ui.painter().text(pos2(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, t, FontId::proportional(12.5), Color32::from_rgb(30, 32, 36));
            if resp.clicked() && !on {
                cad.trim_mode = m;
                cad.selection.clear();
                if let Some(s) = &mut cad.sketch {
                    s.ts = ToolState::default();
                }
            }
        }
    });
    if matches!(cad.trim_mode, T::Inside | T::Outside) {
        let mut removed = None;
        group_opt(ui, "Boundaries", |ui| {
            let items: Vec<String> = sess.ts.trim_bounds.iter().map(|e| format!("Entity<{}>", e + 1)).collect();
            removed = sel_list(ui, &items, true, "Select two entities").removed;
        });
        if let (Some(r), Some(s)) = (removed, &mut cad.sketch) {
            r.from(&mut s.ts.trim_bounds);
            cad.selection = s.ts.trim_bounds.iter().map(|e| Sel::SkEntity(*e)).collect();
        }
    }
}

fn trim_icon(p: &egui::Painter, r: ERect, m: crate::state::TrimMode) {
    use crate::state::TrimMode as T;
    let at = |x: f32, y: f32| pos2(r.left() + r.width() * x, r.top() + r.height() * y);
    let (blue, red) = (Stroke::new(1.8, Color32::from_rgb(30, 90, 200)), Stroke::new(1.6, Color32::from_rgb(215, 40, 40)));
    let gone = Stroke::new(1.2, Color32::from_rgb(170, 178, 190));
    let line = |a: (f32, f32), b: (f32, f32), s: Stroke| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], s);
    };
    match m {
        T::Power => {
            line((0.25, 0.1), (0.25, 0.9), blue);
            line((0.7, 0.1), (0.7, 0.9), blue);
            p.add(egui::Shape::line(vec![at(0.02, 0.7), at(0.3, 0.35), at(0.6, 0.65), at(0.98, 0.25)], red));
        }
        T::Corner => {
            line((0.3, 0.75), (1.0, 0.75), blue);
            line((0.3, 0.75), (0.3, 0.0), blue);
            line((0.0, 0.75), (0.3, 0.75), gone);
            line((0.3, 0.75), (0.3, 1.0), gone);
        }
        T::Inside | T::Outside => {
            let (mid, out) = if m == T::Inside { (gone, blue) } else { (blue, gone) };
            line((0.3, 0.05), (0.3, 0.95), red);
            line((0.7, 0.05), (0.7, 0.95), red);
            line((0.0, 0.5), (0.3, 0.5), out);
            line((0.3, 0.5), (0.7, 0.5), mid);
            line((0.7, 0.5), (1.0, 0.5), out);
        }
        T::Closest => {
            line((0.55, 0.05), (0.55, 0.95), blue);
            line((0.0, 0.5), (0.55, 0.5), blue);
            line((0.55, 0.5), (1.0, 0.5), gone);
            line((0.75, 0.3), (0.95, 0.7), red);
            line((0.95, 0.3), (0.75, 0.7), red);
        }
    }
}

/// PropertyManager of the tools that collect picks until OK.
fn picks_panel(ui: &mut egui::Ui, cad: &mut Cad, sess: &SketchSession, sk: &mendy_document::sketch::Sketch) {
    let name = |e: usize| match sk.entities[e].kind {
        EntityKind::Line { .. } => format!("Line{}", e + 1),
        EntityKind::Circle { .. } => format!("Circle{}", e + 1),
        EntityKind::Arc { .. } => format!("Arc{}", e + 1),
        EntityKind::Spline { .. } => format!("Spline{}", e + 1),
        EntityKind::Ellipse { .. } => format!("Ellipse{}", e + 1),
        EntityKind::Point { .. } => format!("Point{}", e + 1),
    };
    let ts = &sess.ts;
    let (title, hint, items): (&str, &str, Vec<String>) = match sess.tool {
        SketchTool::Offset => ("Entities to Offset", "Click entities, model edges, faces or text", ts.offset_picks.iter().map(|e| name(*e)).chain(ts.offset_shapes.iter().map(|s| match s {
            Sel::Face(f) => format!("Face<{}>", f + 1),
            Sel::SkPoint(p) => sk.live_texts().find(|(_, t)| sk.text_point(t) == *p).map_or("Text".into(), |(_, t)| format!("Text \"{}\"", t.resolved)),
            _ => String::new(),
        })).chain(ts.offset_edges.iter().map(|e| format!("Edge<{}>", e + 1))).collect()),
        SketchTool::Convert => ("Entities to Convert", "Click model edges or faces", ts.convert.iter().map(|s| match s {
            Sel::Face(f) => format!("Face<{}>", f + 1),
            Sel::Edge(e) => format!("Edge<{}>", e + 1),
            _ => String::new(),
        }).chain(ts.ghost_convert.iter().map(|e| format!("Edge<{}> of another component", e + 1))).collect()),
        SketchTool::Fillet => ("Corners to Fillet", "Click corners, or two lines", ts.corners.iter().map(|c| format!("{}, {}", name(c.0), name(c.1))).collect()),
        _ => ("Corners to Chamfer", "Click corners, or two lines", ts.corners.iter().map(|c| format!("{}, {}", name(c.0), name(c.1))).collect()),
    };
    let mut removed = None;
    group_opt(ui, title, |ui| {
        removed = sel_list(ui, &items, true, hint).removed;
        if !items.is_empty() && ui.small_button("Clear Selections").clicked() {
            removed = Some(Removed::All);
        }
    });
    let mut changed = removed.is_some();
    if let (Some(r), Some(s)) = (removed, &mut cad.sketch) {
        match sess.tool {
            SketchTool::Offset => {
                let (n, m, ts) = (s.ts.offset_picks.len(), s.ts.offset_shapes.len(), &mut s.ts);
                match r {
                    Removed::One(i) if i >= n + m => Removed::One(i - n - m).from(&mut ts.offset_edges),
                    Removed::One(i) if i >= n => Removed::One(i - n).from(&mut ts.offset_shapes),
                    Removed::All => {
                        ts.offset_shapes.clear();
                        ts.offset_picks.clear();
                        ts.offset_edges.clear();
                    }
                    r => r.from(&mut ts.offset_picks),
                }
            }
            SketchTool::Convert => {
                let (n, ts) = (s.ts.convert.len(), &mut s.ts);
                match r {
                    Removed::One(i) if i >= n => Removed::One(i - n).from(&mut ts.ghost_convert),
                    Removed::All => {
                        ts.ghost_convert.clear();
                        ts.convert.clear();
                    }
                    r => r.from(&mut ts.convert),
                }
            }
            _ => r.from(&mut s.ts.corners),
        }
    }
    match sess.tool {
        SketchTool::Offset => group_opt(ui, "Parameters", |ui| {
            mm_field(ui, "Distance", &mut cad.offset_dist, 0.001);
            let mut flip = ts.offset_flip;
            if ui.add_enabled(!cad.offset_both && !cad.offset_silhouette, egui::Checkbox::new(&mut flip, "Reverse")).changed() {
                if let Some(s) = &mut cad.sketch {
                    s.ts.offset_flip = flip;
                }
            }
            changed |= ui.checkbox(&mut cad.offset_chain, "Select chain").changed();
            ui.add_enabled(!cad.offset_silhouette, egui::Checkbox::new(&mut cad.offset_both, "Bi-directional"));
            // An open chain closed at its ends: between the two offsets, or
            // (one direction) between it and its offset.
            ui.add_enabled_ui(!cad.offset_silhouette, |ui| {
                ui.checkbox(&mut cad.offset_cap, "Cap ends").on_hover_text("Closes the ends of an open chain with arcs or lines, so it makes a closed profile.");
                ui.add_enabled_ui(cad.offset_cap, |ui| {
                    ui.indent("offset_cap", |ui| {
                        choices(ui, &mut cad.offset_cap_arcs, &[
                            (true, Pic::CapArcs, "Arcs", ""),
                            (false, Pic::CapLines, "Lines", ""),
                        ]);
                    });
                });
            });
            ui.checkbox(&mut cad.offset_silhouette, "Outer silhouette").on_hover_text("Only one outline around everything picked: no holes, and no lines where the offsets overlap. Good for the base of a keychain.");
            let hint = if cad.offset_silhouette { "Click all the letters or faces that it should go around." } else { if ts.offset_picks.is_empty() && !ts.offset_shapes.is_empty() { "Click more faces or text. Reverse goes inwards." } else { "Click beside the entities to choose the side." } };
            ui.label(egui::RichText::new(hint).weak());
        }),
        SketchTool::Convert => group_opt(ui, "Options", |ui| {
            ui.checkbox(&mut cad.convert_chain, "Select chain").on_hover_text("Clicking an edge brings the edges joined to it end to end, around the face clicked.");
        }),
        SketchTool::Fillet => group_opt(ui, "Fillet Parameters", |ui| {
            mm_field(ui, "Radius", &mut cad.fillet_radius, 0.001);
        }),
        SketchTool::Chamfer => group_opt(ui, "Chamfer Parameters", |ui| {
            // SolidWorks' three kinds.
            choices(ui, &mut cad.chamfer_kind, &[
                (1, Pic::ChamferAngle, "Angle-distance", ""),
                (2, Pic::ChamferTwo, "Distance-distance", ""),
                (0, Pic::ChamferEqual, "Equal distance", ""),
            ]);
            match cad.chamfer_kind {
                1 => {
                    mm_field(ui, "Distance", &mut cad.chamfer_dist, 0.001);
                    num_field(ui, "Direction 1 Angle", &mut cad.chamfer_angle, 1.0, 1.0..=179.0, "°");
                }
                2 => {
                    mm_field(ui, "Distance 1", &mut cad.chamfer_dist, 0.001);
                    mm_field(ui, "Distance 2", &mut cad.chamfer_dist2, 0.001);
                }
                _ => {
                    mm_field(ui, "Distance", &mut cad.chamfer_dist, 0.001);
                }
            }
            if cad.chamfer_kind != 0 {
                ui.label(egui::RichText::new("Distance 1 goes along the line clicked first.").weak());
            }
        }),
        _ => {}
    }
    if changed {
        sketch_mode::show_picks(cad);
    }
}

/// Instances to Skip of a feature pattern: the list, and a way to add one by
/// its place (from 1, as the user counts; the seed cannot be skipped).
/// A Bodies box of a pattern or mirror: solid bodies picked in the graphics
/// area or under Solid Bodies in the tree.
fn bodies_box(ui: &mut egui::Ui, cad: &Cad, title: &str, bodies: &mut Vec<BodyMark>, focus: &mut PmFocus, hot: &mut Option<Sel>, hint: &str) {
    group_opt(ui, title, |ui| {
        let items: Vec<String> = bodies.iter().map(|m| cad.find_body(m).map(|b| cad.body_name(b)).unwrap_or_else(|| "(missing body)".to_string())).collect();
        let l = sel_list(ui, &items, *focus == PmFocus::Bodies, hint);
        if l.clicked {
            *focus = PmFocus::Bodies;
        }
        if let Some(b) = l.hot.and_then(|i| bodies.get(i)).and_then(|m| cad.find_body(m)) {
            *hot = Some(Sel::Body(b));
        }
        if let Some(r) = l.removed {
            r.from(bodies);
        }
    });
}

/// One direction of a linear pattern: Spacing and instances, or Up to
/// reference with the spacing following.
fn reach_ui(ui: &mut egui::Ui, cad: &Cad, reach: &mut Option<Reach>, spacing: &mut f64, count: &mut u32, focus: &mut PmFocus, slot: u8) {
    let mut up = reach.is_some();
    choices(ui, &mut up, &[
        (false, Pic::BySpacing, "Spacing and instances", ""),
        (true, Pic::ByReference, "Up to reference", ""),
    ]);
    if up != reach.is_some() {
        *reach = up.then_some(Reach { to: None, offset: 0.0, flip: false });
        if up {
            *focus = PmFocus::Reach(slot);
        }
    }
    match reach {
        Some(r) => {
            let items: Vec<String> = r
                .to
                .iter()
                .map(|p| match p {
                    PlaneRef::Std(s) => s.name().to_string(),
                    PlaneRef::Feature(id) => cad.feature_name(*id),
                    PlaneRef::Face(_) => "Face<1>".to_string(),
                })
                .collect();
            let hint = if slot == 0 { "Reference geometry: a plane or flat face" } else { "Reference geometry: a plane or flat face " };
            if sel_box(ui, &items, *focus == PmFocus::Reach(slot), hint).clicked() {
                *focus = PmFocus::Reach(slot);
            }
            mm_field(ui, "Offset distance", &mut r.offset, 0.0);
            crate::choice::reverse(ui, &mut r.flip, "Reverse offset");
        }
        None => {
            mm_field(ui, "Spacing", spacing, 0.001);
        }
    }
    count_field(ui, "Instances", count);
}

fn skip_ui(ui: &mut egui::Ui, skip: &mut Vec<(u32, u32)>, cols: u32, rows: u32) {
    group_opt(ui, "Instances to Skip", |ui| {
        let name = |c: &(u32, u32)| if rows > 1 { format!("({}, {})", c.0 + 1, c.1 + 1) } else { format!("Instance {}", c.0 + 1) };
        let items: Vec<String> = skip.iter().map(name).collect();
        let l = sel_list(ui, &items, false, "Instances to leave out");
        if let Some(r) = l.removed {
            r.from(skip);
        }
        let id = egui::Id::new("pattern_skip_pick");
        let (mut c, mut r) = ui.ctx().data(|d| d.get_temp::<(u32, u32)>(id)).unwrap_or((2, 1));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut c).update_while_editing(false).range(1..=cols.max(1)).prefix(if rows > 1 { "Col " } else { "No. " }));
            if rows > 1 {
                ui.add(egui::DragValue::new(&mut r).update_while_editing(false).range(1..=rows).prefix("Row "));
            }
            let cell = (c.saturating_sub(1), if rows > 1 { r.saturating_sub(1) } else { 0 });
            let ok = cell != (0, 0) && !skip.contains(&cell) && cell.0 < cols && cell.1 < rows;
            if ui.add_enabled(ok, egui::Button::new("Skip")).clicked() {
                skip.push(cell);
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(id, (c, r)));
        // Instances no longer there are not kept.
        skip.retain(|x| x.0 < cols && x.1 < rows);
    });
}

/// The edges and faces a fillet or chamfer rounds, as one list; returns the
/// one to point out in the graphics area.
fn edge_items(ui: &mut egui::Ui, cad: &Cad, title: &str, edges: &mut Vec<EdgeRef>, faces: &mut Vec<FaceRef>, focused: bool) -> Option<Sel> {
    let mut hot = None;
    group_opt(ui, title, |ui| {
        let items: Vec<String> = (0..edges.len()).map(|i| format!("Edge<{}>", i + 1)).chain((0..faces.len()).map(|i| format!("Face<{}>", i + 1))).collect();
        let l = sel_list(ui, &items, focused, "Select edges or faces in the graphics area");
        hot = l.hot.and_then(|i| match edges.get(i) {
            Some(e) => crate::scene::find_edge(cad, e).map(Sel::Edge),
            None => faces.get(i - edges.len()).and_then(|f| crate::scene::find_face(cad, f)).map(Sel::Face),
        });
        match l.removed {
            Some(Removed::One(i)) if i >= edges.len() => Removed::One(i - edges.len()).from(faces),
            Some(Removed::One(i)) => Removed::One(i).from(edges),
            Some(Removed::All) => {
                edges.clear();
                faces.clear();
            }
            None => {}
        }
        if !items.is_empty() && ui.small_button("Clear Selections").clicked() {
            edges.clear();
            faces.clear();
        }
    });
    hot
}

/// The Type and Positions tabs of the Hole Wizard. Returns the tab clicked:
/// true for Positions.
fn hole_tabs(ui: &mut egui::Ui, positions: bool) -> Option<bool> {
    let mut go = None;
    ui.horizontal(|ui| {
        let w = (ui.available_width() / 2.0 - 4.0).max(60.0);
        for (on, text) in [(false, "Type"), (true, "Positions")] {
            let label = egui::RichText::new(text).strong();
            if ui.add_sized([w, 24.0], egui::Button::selectable(positions == on, label)).clicked() && positions != on {
                go = Some(on);
            }
        }
    });
    go
}

/// The Type tab of the Hole Wizard: what kind of hole, for which screw.
/// "Clearance", off until it is ticked; `new` is what it begins with.
pub fn clearance_field(ui: &mut egui::Ui, v: &mut f64, new: f64, tip: &str) {
    let mut on = *v != 0.0;
    if ui.checkbox(&mut on, "Clearance").on_hover_text(tip).changed() {
        *v = if on { new } else { 0.0 };
    }
    if on {
        num_field(ui, "Clearance (diameter)", v, 0.01, 0.01..=5.0, "mm");
    }
}

pub fn hole_type_ui(ui: &mut egui::Ui, params: &mut HoleParams) {
    let before = (params.kind, params.size.clone(), params.fit, params.tapped, params.insert);
    let inch = params.inch;
    group_opt(ui, "Hole Type", |ui| {
        choices(ui, &mut params.kind, &[
            (HoleType::Counterbore, Pic::Bore, "Counterbore", ""),
            (HoleType::Countersink, Pic::Sink, "Countersink", ""),
            (HoleType::Simple, Pic::Plain, "Hole", ""),
        ]);
        field_row(ui, |ui| {
            name_cell(ui, "Standard");
            combo(ui, "hole_std", if inch { "ANSI Inch" } else { "ISO" }, |ui| {
                for (on, name) in [(false, "ISO"), (true, "ANSI Inch")] {
                    if ui.selectable_label(inch == on, name).clicked() && inch != on {
                        // The size nearest to it in the other standard.
                        params.inch = on;
                        params.size = if on { "1/4" } else { "M6" }.into();
                    }
                }
            });
        });
        field_row(ui, |ui| {
            name_cell(ui, "Type");
            match params.kind {
                HoleType::Counterbore => {
                    let name = if inch { "Socket Head Cap Screw" } else { "Socket Head Cap Screw ISO 4762" };
                    combo(ui, "hole_kind", name, |ui| {
                        let _ = ui.selectable_label(true, name);
                    })
                }
                HoleType::Countersink => {
                    let name = if inch { "Flat Head Screw (82)" } else { "Countersunk Head Screw ISO 10642" };
                    combo(ui, "hole_kind", name, |ui| {
                        let _ = ui.selectable_label(true, name);
                    })
                }
                HoleType::Simple => {
                    let mut now = (params.tapped, params.insert);
                    combo(ui, "hole_kind", if now.1 { "Heat-Set Inserts" } else if now.0 { "Tap Drills" } else { "Screw Clearances" }, |ui| {
                        ui.selectable_value(&mut now, (false, false), "Screw Clearances");
                        ui.selectable_value(&mut now, (true, false), "Tap Drills");
                        ui.selectable_value(&mut now, (false, true), "Heat-Set Inserts").on_hover_text("For brass inserts melted into 3D printed parts. Makers differ a little: check the chart of yours.");
                    });
                    // An insert sits in a blind hole, a little deeper than it.
                    if now.1 && !params.insert {
                        (params.through_all, params.up_to_next) = (false, false);
                    }
                    (params.tapped, params.insert) = now;
                }
            }
        });
    });
    group_opt(ui, "Hole Specifications", |ui| {
        field_row(ui, |ui| {
            name_cell(ui, "Size");
            let shown = if params.size.is_empty() { "Custom".to_string() } else { params.size.clone() };
            combo(ui, "hole_size", &shown, |ui| {
                let names: Vec<&str> = if params.insert && params.kind == HoleType::Simple { mendy_document::extra::INSERT_SIZES.iter().map(|r| r.0).collect() } else { mendy_document::extra::hole_size_names(params.inch) };
                for name in names {
                    if ui.selectable_label(params.size == name, name).clicked() {
                        params.size = name.to_string();
                    }
                }
            });
        });
        let clearance = !(params.kind == HoleType::Simple && params.tapped);
        if clearance && !(params.kind == HoleType::Simple && params.insert) {
            field_row(ui, |ui| {
                name_cell(ui, "Fit");
                let names = ["Close", "Normal", "Loose"];
                combo(ui, "hole_fit", names[params.fit.min(2) as usize], |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut params.fit, i as u8, *n);
                    }
                });
            });
        }
        // The sizes themselves, as SolidWorks' Show custom sizing.
        let custom_id = egui::Id::new("hole_custom");
        let mut custom = ui.ctx().data(|d| d.get_temp::<bool>(custom_id)).unwrap_or(false) || params.size.is_empty();
        if ui.checkbox(&mut custom, "Show custom sizing").changed() {
            ui.ctx().data_mut(|d| d.insert_temp(custom_id, custom));
        }
        if custom {
            let mut changed = mm_field(ui, if clearance { "Through Hole Dia" } else { "Tap Drill Dia" }, &mut params.diameter, 0.01);
            match params.kind {
                HoleType::Counterbore => {
                    changed |= mm_field(ui, "C'bore Dia", &mut params.cbore_diameter, 0.01);
                    changed |= mm_field(ui, "C'bore Depth", &mut params.cbore_depth, 0.01);
                }
                HoleType::Countersink => {
                    changed |= mm_field(ui, "C'sink Dia", &mut params.csk_diameter, 0.01);
                    changed |= num_field(ui, "C'sink Angle", &mut params.csk_angle_deg, 1.0, 30.0..=150.0, "°");
                }
                HoleType::Simple => {}
            }
            // Sized by hand from now on.
            if changed {
                params.size.clear();
            }
        } else {
            let mut text = format!("Ø{}", params.diameter);
            match params.kind {
                HoleType::Counterbore => text += &format!("   C'bore Ø{} × {}", params.cbore_diameter, params.cbore_depth),
                HoleType::Countersink => text += &format!("   C'sink Ø{} × {}°", params.csk_diameter, params.csk_angle_deg),
                HoleType::Simple => {}
            }
            ui.label(text);
        }
    });
    group_opt(ui, "End Condition", |ui| {
        field_row(ui, |ui| {
            let mut end = (params.through_all, params.up_to_next);
            combo(ui, "hole_end", if end.1 { "Up To Next" } else if end.0 { "Through All" } else { "Blind" }, |ui| {
                ui.selectable_value(&mut end, (false, false), "Blind");
                ui.selectable_value(&mut end, (true, false), "Through All");
                ui.selectable_value(&mut end, (true, true), "Up To Next");
            });
            (params.through_all, params.up_to_next) = end;
        });
        if !params.through_all {
            let tap = params.tapped && params.kind == HoleType::Simple;
            mm_field(ui, if tap { "Tap Drill Depth" } else { "Depth" }, &mut params.depth, 0.01);
            if tap {
                // Twice the size unless set, as far as the drill goes.
                let mut deep = params.thread().and_then(|t| t.1).unwrap_or(params.depth);
                if mm_field(ui, "Thread Depth", &mut deep, 0.01) {
                    params.thread_depth = deep.clamp(0.01, params.depth);
                }
            }
            if params.teardrop.is_none() {
                ui.checkbox(&mut params.drill_tip, "Drill point at the bottom (118°)");
            }
        }
    });
    group_opt(ui, "Options", |ui| {
        if params.kind == HoleType::Counterbore {
            let mut on = params.head_clearance > 0.0;
            ui.checkbox(&mut on, "Head clearance").on_hover_text("Room above the head: the counterbore is so much deeper.");
            if on {
                params.head_clearance = params.head_clearance.max(0.01);
                mm_field(ui, "Head Clearance", &mut params.head_clearance, 0.01);
            } else {
                params.head_clearance = 0.0;
            }
        }
        let wide = if params.kind == HoleType::Counterbore { params.cbore_diameter } else { params.diameter };
        for (csk, name, dia) in [(&mut params.near_csk, "Near side countersink", wide), (&mut params.far_csk, "Far side countersink", params.diameter)] {
            // A countersunk hole has one there already.
            if name.starts_with("Near") && params.kind == HoleType::Countersink {
                *csk = None;
                continue;
            }
            let mut on = csk.is_some();
            ui.checkbox(&mut on, name);
            if on {
                let c = csk.get_or_insert([dia * 1.2, 90.0]);
                mm_field(ui, "Diameter", &mut c[0], 0.01);
                num_field(ui, "Angle", &mut c[1], 1.0, 30.0..=150.0, "°");
            } else {
                *csk = None;
            }
        }
    });
    group_opt(ui, "3D Printing", |ui| {
        clearance_field(ui, &mut params.clearance, 0.2, "Holes print smaller than they are drawn: so much is added to the diameter.");
        let mut on = params.teardrop.is_some();
        ui.checkbox(&mut on, "Teardrop").on_hover_text("For holes that lie flat as the part is printed: a roof over them needs no support.");
        if !on {
            params.teardrop = None;
            return;
        }
        let t = params.teardrop.get_or_insert_with(Default::default);
        choices(ui, &mut t.flat, &[
            (false, Pic::DropPointed, "Pointed", "The roof runs to a point"),
            (true, Pic::DropFlat, "Flat top", "Cut off level with the circle: a short bridge"),
        ]);
        num_field(ui, "Roof Angle", &mut t.angle_deg, 1.0, 30.0..=60.0, "°");
        field_row(ui, |ui| {
            name_cell(ui, "Up");
            let names = mendy_document::Teardrop::UPS;
            combo(ui, "hole_up", names[t.up.min(5) as usize], |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut t.up, i as u8, *n);
                }
            });
        });
        ui.add(egui::Label::new(egui::RichText::new("Up: away from the bed as the part is printed.").size(11.5).weak()).wrap());
    });
    if (params.kind, params.size.clone(), params.fit, params.tapped, params.insert) != before {
        params.apply_size();
    }
}

/// The Linear and Circular Sketch Pattern PropertyManagers, as in
/// SolidWorks: directions or a center, spacing, instances, entities and
/// instances to skip.
fn pattern_panel(ui: &mut egui::Ui, cad: &mut Cad, kind: Xform, sk: &mendy_document::sketch::Sketch, seeds: &[usize]) {
    let line_name = |e: usize| if sk.entities.get(e).is_some_and(|x| x.reference.is_some()) { format!("Edge<{}>", e + 1) } else { format!("Line{}", e + 1) };
    let mut pick = cad.xform.pick;
    if kind == Xform::Linear {
        for k in 0..2 {
            let title = ["Direction 1", "Direction 2"][k];
            let which = [PatPick::Dir1, PatPick::Dir2][k];
            let mut body = |ui: &mut egui::Ui, x: &mut XformParams| {
                let d = &mut x.dirs[k];
                ui.horizontal(|ui| {
                    if flip_button(ui).clicked() {
                        d.reverse = !d.reverse;
                    }
                    ui.label("Direction:");
                });
                let items = vec![d.line.map_or_else(|| ["X-axis", "Y-axis"][k].to_string(), line_name)];
                let l = sel_list(ui, &items, pick == which, ["Pick a line or an edge for Direction 1", "Pick a line or an edge for Direction 2"][k]);
                if l.clicked {
                    pick = which;
                }
                if l.removed.is_some() {
                    d.line = None;
                }
                mm_field(ui, "Spacing", &mut d.spacing, 0.001);
                count_field(ui, "Instances", &mut d.count);
                if d.line.is_none() {
                    num_field(ui, "Angle", &mut d.angle_deg, 1.0, -360.0..=360.0, "°");
                }
            };
            if k == 0 {
                group_opt(ui, title, |ui| body(ui, &mut cad.xform));
            } else {
                let mut on = cad.xform.dir2_on;
                group_check(ui, title, &mut on, |ui| body(ui, &mut cad.xform));
                cad.xform.dir2_on = on;
            }
        }
    } else {
        let seed = sketch_mode::seed_point(sk, seeds);
        group_opt(ui, "Parameters", |ui| {
            let x = &mut cad.xform;
            ui.horizontal(|ui| {
                if flip_button(ui).clicked() {
                    x.reverse = !x.reverse;
                }
                ui.label("Center:");
            });
            let items = vec![match x.center_point {
                Some(mendy_document::sketch::ORIGIN) => "Origin".to_string(),
                Some(p) => format!("Point{}", p + 1),
                None => "Center X, Y below".to_string(),
            }];
            let l = sel_list(ui, &items, pick == PatPick::Center, "Pick the center point");
            if l.clicked {
                pick = PatPick::Center;
            }
            if l.removed.is_some() {
                x.center_point = None;
            }
            if x.center_point.is_none() {
                num_field(ui, "Center X", &mut x.center.x, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "Center Y", &mut x.center.y, 0.5, -1e6..=1e6, "mm");
            }
            num_field(ui, "Spacing", &mut x.angle_deg, 1.0, -360.0..=360.0, "°");
            ui.checkbox(&mut x.equal, "Equal spacing");
            count_field(ui, "Instances", &mut x.count);
            // Where the seed is from the center: moving it moves the center.
            if let (Some(seed), None) = (seed, x.center_point) {
                let off = seed - x.center;
                let (mut r, mut a) = (off.length(), off.y.atan2(off.x).to_degrees());
                let changed = mm_field(ui, "Radius", &mut r, 0.0) | num_field(ui, "Arc Angle", &mut a, 1.0, -360.0..=360.0, "°");
                if changed {
                    x.center = seed - DVec2::from_angle(a.to_radians()) * r;
                }
            }
        });
    }
    let mut clear = false;
    let mut removed = None;
    group_opt(ui, "Entities to Pattern", |ui| {
        let items: Vec<String> = seeds.iter().map(|e| format!("Entity<{}>", e + 1)).collect();
        let l = sel_list(ui, &items, pick == PatPick::Entities, SKETCH_HINT);
        if l.clicked {
            pick = PatPick::Entities;
        }
        removed = l.removed;
        clear = !items.is_empty() && ui.small_button("Clear Selections").clicked();
    });
    group_opt(ui, "Instances to Skip", |ui| {
        let x = &mut cad.xform;
        let items: Vec<String> = x.skip.iter().map(|(i, j)| if kind == Xform::Linear { format!("({}, {})", i + 1, j + 1) } else { format!("({})", i + 1) }).collect();
        let l = sel_list(ui, &items, pick == PatPick::Skip, "Click the dots of the instances to leave out");
        if l.clicked {
            pick = PatPick::Skip;
        }
        if let Some(r) = l.removed {
            r.from(&mut x.skip);
        }
    });
    if pick != cad.xform.pick {
        cad.xform.pick = pick;
        cad.set_status(match pick {
            PatPick::Dir1 | PatPick::Dir2 => "Click a line, a centerline or a straight model edge for the direction.",
            PatPick::Center => "Click a point, the origin, or a circle or arc for its center.",
            PatPick::Skip => "Click the dots of the instances to leave out; click again to bring one back.",
            PatPick::Entities | PatPick::From | PatPick::To => "",
        });
    }
    if clear || removed.is_some() {
        if let Some(s) = &mut cad.sketch {
            removed.unwrap_or(Removed::All).from(&mut s.ts.mirror_list);
        }
        sketch_mode::mirror_selection(cad);
    }
}

pub(crate) fn sketch_pm(ui: &mut egui::Ui, cad: &mut Cad) {
    let sess = cad.sketch.clone().unwrap();
    let Some(sk) = cad.doc.sketch(sess.feature).cloned() else { return };
    let sel: Vec<Sel> = cad.selection.iter().copied().filter(|s| matches!(s, Sel::SkEntity(_) | Sel::SkPoint(_) | Sel::SkConstraint(_))).collect();
    // Model edges picked for a relation have nothing to edit.
    let ents: Vec<usize> = sel.iter().filter_map(|s| if let Sel::SkEntity(e) = s { Some(*e) } else { None }).filter(|e| sk.entities[*e].reference.is_none()).collect();
    let kind_icon = |e: usize| match sk.entities[e].kind {
        EntityKind::Line { .. } if sk.entities[e].construction => Icon::Centerline,
        EntityKind::Line { .. } => Icon::Line,
        EntityKind::Circle { .. } => Icon::Circle,
        EntityKind::Arc { .. } => Icon::Arc,
        EntityKind::Point { .. } => Icon::Point,
        EntityKind::Spline { .. } => Icon::Spline,
        EntityKind::Ellipse { .. } => Icon::Ellipse,
    };
    // Title: the tool, or what is selected ("Line Properties").
    let (title, icon) = match sess.tool {
        SketchTool::Select => match sel[..] {
            [Sel::SkEntity(e)] => {
                let t = match sk.entities[e].kind {
                    _ if sk.entities[e].reference.is_some() => "Model Edge",
                    EntityKind::Line { .. } => "Line Properties",
                    EntityKind::Circle { .. } => "Circle",
                    EntityKind::Arc { .. } => "Arc",
                    EntityKind::Point { .. } => "Point",
                    EntityKind::Spline { .. } => "Spline",
                    EntityKind::Ellipse { .. } => "Ellipse",
                };
                (t, kind_icon(e))
            }
            [Sel::SkPoint(_)] => ("Point", Icon::Point),
            [Sel::SkConstraint(_)] => ("Dimension", Icon::SmartDim),
            _ => ("Properties", Icon::Sketch),
        },
        t => tool_name(t).unwrap_or(("Sketch", Icon::Sketch)),
    };
    let hole = matches!(sess.after, AfterSketch::Hole(_));
    let (ok, cancel) = if hole { pm_header(ui, "Hole Position", Icon::Hole) } else { pm_header(ui, title, icon) };
    if ok && sess.tool.waits() && sess.ts.pending() {
        sketch_mode::apply_tool(cad);
        return;
    }
    // Placing holes: OK makes them, Cancel leaves without.
    if hole && (ok || cancel) {
        commands::exit_sketch(cad, ok);
        return;
    }
    if let AfterSketch::Hole(mut params) = sess.after.clone() {
        let tab = egui::Id::new("hole_sketch_tab");
        let positions = ui.ctx().data(|d| d.get_temp::<bool>(tab)).unwrap_or(true);
        if let Some(go) = hole_tabs(ui, positions) {
            ui.ctx().data_mut(|d| d.insert_temp(tab, go));
        }
        if !positions {
            hole_type_ui(ui, &mut params);
            if let Some(s) = &mut cad.sketch {
                s.after = AfterSketch::Hole(params);
            }
            return;
        }
    }
    if ok || cancel {
        set_tool(cad, SketchTool::Select);
        cad.selection.clear();
        return;
    }
    if let SketchTool::Xform(kind @ (Xform::Linear | Xform::Circular)) = sess.tool {
        pattern_panel(ui, cad, kind, &sk, &sess.ts.mirror_list);
        return;
    }
    if let SketchTool::Xform(kind) = sess.tool {
        let mut clear = false;
        let mut removed = None;
        group_opt(ui, "Entities", |ui| {
            let items: Vec<String> = sess.ts.mirror_list.iter().map(|e| format!("Entity<{}>", e + 1)).collect();
            let l = sel_list(ui, &items, !cad.xform.placing(sess.tool), SKETCH_HINT);
            if l.clicked && cad.xform.placing(sess.tool) {
                (cad.xform.pick, cad.xform.base, cad.xform.shift) = (PatPick::Entities, None, DVec2::ZERO);
            }
            removed = l.removed;
            clear = !items.is_empty() && ui.small_button("Clear Selections").clicked();
        });
        group_opt(ui, "Parameters", |ui| {
            let x = &mut cad.xform;
            let by_points = matches!(kind, Xform::Move | Xform::Copy);
            if by_points {
                let was = x.from_to;
                ui.horizontal(|ui| {
                    ui.radio_value(&mut x.from_to, true, "From/To");
                    ui.radio_value(&mut x.from_to, false, "X/Y");
                });
                if was != x.from_to {
                    x.pick = if x.from_to && !sess.ts.mirror_list.is_empty() { PatPick::From } else { PatPick::Entities };
                    (x.base, x.shift) = (None, DVec2::ZERO);
                }
            }
            if by_points && x.from_to {
                ui.label("Start point:");
                let items: Vec<String> = x.base.iter().map(|b| format!("({}, {})", fmt_mm(b.x), fmt_mm(b.y))).collect();
                let l = sel_list(ui, &items, x.placing(sess.tool), "Click the point to move from");
                if l.removed.is_some() || (l.clicked && !x.placing(sess.tool)) {
                    (x.pick, x.base, x.shift) = (PatPick::From, None, DVec2::ZERO);
                }
            }
            if by_points && !x.from_to {
                num_field(ui, "ΔX", &mut x.shift.x, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "ΔY", &mut x.shift.y, 0.5, -1e6..=1e6, "mm");
            }
            if kind == Xform::Rotate {
                num_field(ui, "Angle", &mut x.angle_deg, 1.0, -360.0..=360.0, "°");
            }
            if kind == Xform::Scale {
                num_field(ui, "Scale", &mut x.scale, 0.01, 0.001..=1000.0, "");
            }
            if kind == Xform::Copy {
                count_field(ui, "Copies", &mut x.count);
            }
            if matches!(kind, Xform::Rotate | Xform::Scale) {
                num_field(ui, "Center X", &mut x.center.x, 0.5, -1e6..=1e6, "mm");
                num_field(ui, "Center Y", &mut x.center.y, 0.5, -1e6..=1e6, "mm");
            }
        });
        if clear || removed.is_some() {
            if let Some(s) = &mut cad.sketch {
                removed.unwrap_or(Removed::All).from(&mut s.ts.mirror_list);
            }
            sketch_mode::mirror_selection(cad);
        }
        return;
    }
    if sess.tool == SketchTool::Mirror {
        let name = |e: usize| match sk.entities[e].kind {
            EntityKind::Line { .. } => format!("Line{}", e + 1),
            EntityKind::Circle { .. } => format!("Circle{}", e + 1),
            EntityKind::Arc { .. } => format!("Arc{}", e + 1),
            EntityKind::Spline { .. } => format!("Spline{}", e + 1),
                        EntityKind::Ellipse { .. } => format!("Ellipse{}", e + 1),
            EntityKind::Point { .. } => format!("Point{}", e + 1),
        };
        let pick_axis = sess.ts.mirror_pick_axis;
        let mut focus = None;
        let mut clear = false;
        let mut removed = None;
        group_opt(ui, "Entities to Mirror", |ui| {
            let items: Vec<String> = sess.ts.mirror_list.iter().map(|e| name(*e)).collect();
            let l = sel_list(ui, &items, !pick_axis, SKETCH_HINT);
            if l.clicked {
                focus = Some(false);
            }
            removed = l.removed;
            if !items.is_empty() && ui.small_button("Clear Selections").clicked() {
                clear = true;
            }
        });
        group_opt(ui, "Mirror About", |ui| {
            let items: Vec<String> = sess.ts.mirror_axis.iter().map(|e| name(*e)).collect();
            if sel_box(ui, &items, pick_axis, "Click a centerline, a line or a model edge").clicked() {
                focus = Some(true);
            }
        });
        if let Some(s) = &mut cad.sketch {
            if let Some(f) = focus {
                s.ts.mirror_pick_axis = f;
            }
            if clear || removed.is_some() {
                removed.unwrap_or(Removed::All).from(&mut s.ts.mirror_list);
            }
        }
        if clear || removed.is_some() {
            sketch_mode::mirror_selection(cad);
        }
        return;
    }
    if matches!(sess.tool, SketchTool::Offset | SketchTool::Fillet | SketchTool::Chamfer | SketchTool::Convert) {
        picks_panel(ui, cad, &sess, &sk);
        return;
    }
    if sess.tool == SketchTool::Trim {
        trim_panel(ui, cad, &sess);
        return;
    }
    if sel.len() > 1 {
        let mut removed = None;
        group_opt(ui, "Selected Entities", |ui| {
            let items: Vec<String> = sel
                .iter()
                .map(|s| match s {
                    Sel::SkEntity(e) if sk.entities[*e].reference.is_some() => "Edge<1> of the model".to_string(),
                    Sel::SkPoint(p) if sk.live_entities().any(|(i, x)| x.reference.is_some() && matches!(x.kind, EntityKind::Point { .. }) && sk.entity_points(i).contains(p)) => "Vertex of the model".to_string(),
                    Sel::SkEntity(e) => match sk.entities[*e].kind {
                        EntityKind::Line { .. } => format!("Line{}", e + 1),
                        EntityKind::Circle { .. } => format!("Circle{}", e + 1),
                        EntityKind::Arc { .. } => format!("Arc{}", e + 1),
                        EntityKind::Point { .. } => format!("Point{}", e + 1),
                        EntityKind::Spline { .. } => format!("Spline{}", e + 1),
                        EntityKind::Ellipse { .. } => format!("Ellipse{}", e + 1),
                    },
                    Sel::SkPoint(p) => format!("Point{}", p + 1),
                    _ => "Dimension".to_string(),
                })
                .collect();
            removed = sel_list(ui, &items, false, "").removed;
        });
        match removed {
            Some(Removed::One(i)) => cad.selection.retain(|x| *x != sel[i]),
            Some(Removed::All) => cad.selection.clear(),
            None => {}
        }
    }
    if let AfterSketch::Hole(_) = sess.after {
        ui.add(egui::Label::new(egui::RichText::new("Click to place hole centers, dimension them, then click OK.").color(ACCENT)).wrap());
    }
    match sess.tool {
        SketchTool::Segment => group_opt(ui, "Segment Parameters", |ui| {
            choices(ui, &mut cad.segment_divide, &[
                (false, Pic::SegmentPoints, "Sketch points", "Points on it, equally spaced"),
                (true, Pic::SegmentParts, "Sketch segments", "Divided into equal parts"),
            ]);
            let mut n = cad.segments as f64;
            if num_field(ui, "Number of segments", &mut n, 0.1, 2.0..=200.0, "") {
                cad.segments = n.round() as u32;
            }
        }),
        SketchTool::CenterRect | SketchTool::Shape(mendy_document::shapes::Shape::Rect3Center) => group_opt(ui, "Rectangle Type", |ui| {
            use mendy_document::shapes::CenterLines;
            let was = crate::prefs::center_lines();
            let mut on = was != CenterLines::None;
            let mut now = was;
            if ui.checkbox(&mut on, "Add construction lines").changed() {
                now = if on { CenterLines::Corners } else { CenterLines::None };
            }
            if on {
                ui.indent("center_lines", |ui| {
                    ui.radio_value(&mut now, CenterLines::Corners, "From Corners");
                    ui.radio_value(&mut now, CenterLines::Midpoints, "From Midpoints");
                });
            }
            if now != was {
                crate::prefs::set_center_lines(now);
            }
        }),
        SketchTool::Shape(mendy_document::shapes::Shape::Polygon) => group_opt(ui, "Parameters", |ui| {
            choices(ui, &mut cad.polygon_inscribed, &[
                (true, Pic::Inscribed, "Inscribed circle", "The corners lie on the circle"),
                (false, Pic::Circumscribed, "Circumscribed circle", "The sides touch the circle"),
            ]);
            let mut n = cad.polygon_sides as f64;
            if num_field(ui, "Sides", &mut n, 0.2, 3.0..=100.0, "") {
                cad.polygon_sides = n.round() as u32;
            }
        }),
        _ => {}
    }
    if crate::spline_ui::selected(cad, &sk).is_some() {
        group_opt(ui, "Spline Parameters", |ui| crate::spline_ui::panel(ui, cad));
    }
    if !sel.is_empty() || sess.tool == SketchTool::Select {
        // Existing relations
        let mine: Vec<usize> = sk
            .live_constraints()
            .filter(|(ci, c)| {
                sel.iter().any(|s| match s {
                    Sel::SkEntity(e) => c.kind.entities().contains(e) || sk.entity_points(*e).iter().any(|p| c.kind.points().contains(p)),
                    Sel::SkPoint(p) => c.kind.points().contains(p),
                    Sel::SkConstraint(x) => x == ci,
                    _ => false,
                })
            })
            .map(|(ci, _)| ci)
            .collect();
        // Converted entities are On Edge: deleting that relation breaks the
        // link, as in SolidWorks.
        let on_edge: Vec<usize> = ents.iter().copied().filter(|e| sk.entities[*e].converted.is_some() || sk.entities[*e].plane.is_some()).collect();
        // What is held without a relation is told as well, or it would be
        // Fully Defined for no reason to be seen.
        let held: Vec<(usize, &'static str)> = ents.iter().filter_map(|e| Some((*e, match mendy_document::sketch_ops::hold_of(&sk, *e)? {
            mendy_document::sketch_ops::Hold::Fixed => "Fix",
            mendy_document::sketch_ops::Hold::Patterned => "Patterned",
        }))).collect();
        let mut del = None;
        let mut unlink = None;
        let mut loose = None;
        group_opt(ui, "Existing Relations", |ui| {
            let gone = cad.sketch.as_ref().and_then(|s| cad.lost.get(&s.feature)).cloned().unwrap_or_default();
            let mut items: Vec<(String, &'static str, bool)> = mine
                .iter()
                .map(|ci| {
                    let k = &sk.constraints[*ci].kind;
                    let label = match k.display_value() {
                        Some(v) => format!("{}  {}", k.name(), crate::scene::fmt_dim(k, v)),
                        None => k.name().to_string(),
                    };
                    (label, k.name(), sk.report.bad_constraints.contains(ci) || crate::scene::on_lost(&sk, &gone, k))
                })
                .collect();
            items.extend(on_edge.iter().map(|e| (if sk.entities[*e].plane.is_some() { "On Plane".to_string() } else { "On Edge".to_string() }, "On Edge", sk.entities[*e].dangling || gone.contains(e))));
            items.extend(held.iter().map(|h| (h.1.to_string(), h.1, false)));
            match relation_list(ui, &items) {
                Some(i) if i < mine.len() => del = Some(mine[i]),
                Some(i) if i >= mine.len() + on_edge.len() => loose = held.get(i - mine.len() - on_edge.len()).map(|h| h.0),
                Some(i) => unlink = on_edge.get(i - mine.len()).copied(),
                None => {}
            }
            let one = ents.first().copied().filter(|_| sel.len() == 1);
            let (text, color) = match (sk.state(), one) {
                (DefinitionState::OverDefined, _) => ("Over Defined", Color32::from_rgb(200, 0, 0)),
                (_, Some(e)) if sk.entity_defined(e) => ("Fully Defined", Color32::BLACK),
                (DefinitionState::FullyDefined, _) => ("Fully Defined", Color32::BLACK),
                _ => ("Under Defined", Color32::from_rgb(0, 40, 200)),
            };
            info_row(ui, text, color);
        });
        if let Some(e) = loose {
            cad.checkpoint();
            if let Some(s) = cad.active_sketch_mut() {
                mendy_document::sketch_ops::let_go(s, e);
                s.solve();
            }
            return;
        }
        if let Some(e) = unlink {
            cad.checkpoint();
            if let Some(s) = cad.active_sketch_mut() {
                mendy_document::sketch_ops::unlink(s, e);
                s.solve();
            }
            return;
        }
        if let Some(ci) = del {
            cad.checkpoint();
            if let Some(s) = cad.active_sketch_mut() {
                s.delete_constraint(ci);
                s.solve();
            }
            return;
        }
        let mut rels = sketch_mode::available_relations(&sk, &sel);
        let pierce = sketch_mode::pierce_of(cad, &sel);
        if pierce.is_some() {
            rels.insert(0, ("Pierce", vec![]));
        }
        if !rels.is_empty() {
            let mut add = None;
            group_opt(ui, "Add Relations", |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (name, cs) in rels {
                    let w = ui.available_width();
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 24.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect(r, 0.0, Color32::from_rgb(229, 241, 251), Stroke::new(1.0, Color32::from_rgb(160, 200, 235)), StrokeKind::Inside);
                    }
                    relation_badge(ui.painter(), pos2(r.left() + 13.0, r.center().y), name, false);
                    ui.painter().text(pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(12.5), Color32::from_rgb(20, 20, 20));
                    if resp.clicked() {
                        add = Some(cs);
                    }
                }
                if let Some((why, _)) = cad.relation_note.as_ref().filter(|n| n.1 == cad.selection) {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(egui::RichText::new(why).color(Color32::from_rgb(200, 90, 0))).wrap());
                }
            });
            if let Some(cs) = add {
                match pierce.filter(|_| cs.is_empty()) {
                    Some(p) => sketch_mode::add_pierce(cad, p),
                    None => sketch_mode::add_relation(cad, cs),
                }
                return;
            }
        }
    }
    crate::equations_ui::text_pm(ui, cad);
    if ents.is_empty() {
        cad.param_edit = None;
        return;
    }
    group_opt(ui, "Options", |ui| {
        let mut cons = ents.iter().all(|e| sk.entities[*e].construction);
        if ui.checkbox(&mut cons, "For construction").changed() {
            cad.checkpoint();
            if let Some(s) = cad.active_sketch_mut() {
                for e in &ents {
                    s.entities[*e].construction = cons;
                }
            }
        }
    });
    if ents.len() != 1 {
        cad.param_edit = None;
        return;
    }
    // Parameters: editable while the entity is free to move.
    let e = ents[0];
    let mut moves: Vec<(usize, DVec2)> = vec![];
    let mut new_radius: Option<f64> = None;
    let free = !sk.entity_defined(e) && sk.entities[e].converted.is_none();
    group_opt(ui, "Parameters", |ui| {
        ui.add_enabled_ui(free, |ui| match sk.entities[e].kind {
            EntityKind::Line { a, b } => {
                let d = sk.p(b) - sk.p(a);
                let mut len = d.length();
                let mut ang = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
                let mut changed = num_field(ui, "Length", &mut len, 0.5, 0.001..=1e6, "mm");
                changed |= num_field(ui, "Angle", &mut ang, 1.0, -360.0..=360.0, "°");
                if changed {
                    let v = DVec2::from_angle(ang.to_radians()) * len;
                    // Move the end that can move.
                    if sk.report.point_defined.get(b).copied().unwrap_or(false) {
                        moves.push((a, sk.p(b) - v));
                    } else {
                        moves.push((a, sk.p(a)));
                        moves.push((b, sk.p(a) + v));
                    }
                }
            }
            EntityKind::Circle { center, radius } => {
                let (mut c, mut r) = (sk.p(center), radius);
                let mut moved = num_field(ui, "X", &mut c.x, 0.5, -1e6..=1e6, "mm");
                moved |= num_field(ui, "Y", &mut c.y, 0.5, -1e6..=1e6, "mm");
                if moved {
                    moves.push((center, c));
                }
                if num_field(ui, "Radius", &mut r, 0.5, 0.001..=1e6, "mm") {
                    new_radius = Some(r);
                }
            }
            EntityKind::Arc { center, .. } => {
                let mut c = sk.p(center);
                let mut moved = num_field(ui, "Center X", &mut c.x, 0.5, -1e6..=1e6, "mm");
                moved |= num_field(ui, "Center Y", &mut c.y, 0.5, -1e6..=1e6, "mm");
                if moved {
                    moves.push((center, c));
                }
                let mut r = sk.radius(e).unwrap_or(0.0);
                if num_field(ui, "Radius", &mut r, 0.5, 0.001..=1e6, "mm") {
                    new_radius = Some(r);
                }
            }
            EntityKind::Ellipse { center, a, b } => {
                let c = sk.p(center);
                ui.label(format!("Radii: {} and {} {}. Drag its points to change them.", fmt_mm(sk.p(a).distance(c)), fmt_mm(sk.p(b).distance(c)), crate::units::sym()));
            }
            EntityKind::Spline { .. } => {
                ui.label(format!("{} points. Drag a point to reshape the curve.", sk.entity_points(e).len()));
            }
            EntityKind::Point { p } => {
                let mut c = sk.p(p);
                let mut moved = num_field(ui, "X", &mut c.x, 0.5, -1e6..=1e6, "mm");
                moved |= num_field(ui, "Y", &mut c.y, 0.5, -1e6..=1e6, "mm");
                if moved {
                    moves.push((p, c));
                }
            }
        });
    });
    if moves.is_empty() && new_radius.is_none() {
        return;
    }
    if cad.param_edit != Some(e) {
        cad.checkpoint();
        cad.param_edit = Some(e);
    }
    if let Some(s) = cad.active_sketch_mut() {
        moves.retain(|(p, _)| !s.points[*p].fixed);
        if let (Some(r), EntityKind::Circle { center, .. }) = (new_radius, s.entities[e].kind) {
            s.entities[e].kind = EntityKind::Circle { center, radius: r };
        }
        s.solve_with_drag(&moves);
        // An arc has no radius of its own: drive it with a dimension for one
        // solve, so relations such as tangency are respected.
        if let (Some(r), EntityKind::Arc { .. }) = (new_radius, s.entities[e].kind) {
            let before: Vec<DVec2> = s.points.iter().map(|p| p.pos).collect();
            let id = s.add_constraint(Constraint::Radius { e, value: r }, DVec2::ZERO);
            s.solve();
            if s.state() == DefinitionState::OverDefined {
                for (p, pos) in s.points.iter_mut().zip(before) {
                    p.pos = pos;
                }
            }
            s.constraints.remove(id);
            s.solve();
        }
    }
}

// ---------------------------------------------------------------------
// Viewport overlays
// ---------------------------------------------------------------------

fn relation_glyph(c: &Constraint) -> Option<&'static str> {
    Some(match c {
        Constraint::Horizontal(_) | Constraint::HorizontalPoints(..) => "—",
        Constraint::Vertical(_) | Constraint::VerticalPoints(..) => "|",
        Constraint::Parallel(..) => "//",
        Constraint::Perpendicular(..) => "L",
        Constraint::Collinear(..) => "C",
        Constraint::Equal(..) => "=",
        Constraint::Tangent(..) => "T",
        Constraint::Symmetric(..) => "S",
        Constraint::Concentric(..) => "O",
        Constraint::Midpoint(..) | Constraint::Between(..) => "M",
        Constraint::FixPoint(..) => "F",
        Constraint::Coincident(..) | Constraint::PointOnLine(..) | Constraint::PointOnCircle(..) => "x",
        _ => return None,
    })
}

/// The Sketch tab while a 3D sketch is open: its tools, as SolidWorks shows
/// them, and Exit Sketch.
fn sketch3d_ribbon(ui: &mut egui::Ui, cad: &mut Cad, big: f32) {
    use crate::sketch3d::Tool3;
    if icon_button(ui, Icon::ExitSketch, big, Some("Exit\nSketch"), false, true, "Closes the 3D sketch and keeps it.").clicked() {
        commands::commit_pm(cad);
        return;
    }
    let _ = icon_button(ui, Icon::Sketch3d, big, Some("3D\nSketch"), true, true, "The 3D sketch is open.");
    let tool = |ui: &mut egui::Ui, cad: &mut Cad, i: Icon, l: &str, t: Tool3, tip: &str, size: f32| {
        if icon_button(ui, i, size, Some(l), cad.s3.tool == t, true, tip).clicked() {
            cad.s3.tool = t;
            cad.s3.last = None;
            cad.s3.dim.clear();
            cad.s3.arc.clear();
        }
    };
    tool(ui, cad, Icon::SmartDim, "Smart\nDimension", Tool3::Dim, "A line (its length), an arc or circle (its radius or diameter), two points (between them), or two lines (their angle).", big);
    ui.separator();
    let s = big * 0.8;
    tool(ui, cad, Icon::Line, "Line", Tool3::Line, "Lines in space: click points; Tab changes the plane; double-click or Esc ends the chain.", s);
    tool(ui, cad, Icon::Centerline, "Centerline", Tool3::Centerline, "Construction lines: held by relations, not part of the path.", s);
    tool(ui, cad, Icon::Arc, "Centerpoint\nArc", Tool3::Arc, "On the space plane: click the center, the start, then the end; it goes the way the mouse turns.", s);
    tool(ui, cad, Icon::TangentArc, "Tangent\nArc", Tool3::TangentArc, "Click the end of a line or arc, then where the arc ends; it leaves tangent and keeps going.", s);
    tool(ui, cad, Icon::Arc3, "3 Point\nArc", Tool3::Arc3, "Click the start, the end, then a point the arc passes through.", s);
    tool(ui, cad, Icon::Circle, "Circle", Tool3::Circle, "On the space plane: click the center, then the radius.", s);
    tool(ui, cad, Icon::Spline, "Spline", Tool3::Spline, "A smooth curve through the points clicked; double-click or Esc ends it.", s);
    tool(ui, cad, Icon::Point, "Point", Tool3::Point, "A point in space.", s);
    ui.separator();
    tool(ui, cad, Icon::Trim, "Trim\nEntities", Tool3::Trim, "Click the piece of a line, arc or circle to cut off, up to what crosses it; with nothing crossing, all of it.", s);
    tool(ui, cad, Icon::Extend, "Extend\nEntities", Tool3::Extend, "Click a line or arc near its end: it runs on to the next entity in its way.", s);
    tool(ui, cad, Icon::Convert, "Convert\nEntities", Tool3::Convert, "Click model edges (or a face, for all its edges): they come into the 3D sketch, fixed where they are.", s);
    tool(ui, cad, Icon::Curve, "Intersection\nCurve", Tool3::Intersect, "Click a plane or flat face: the curves where it cuts the model come into the 3D sketch.", s);
    ui.separator();
    tool(ui, cad, Icon::Move, "Select", Tool3::Select, "Select and drag points and lines; double-click a dimension to change it.", big * 0.8);
}

#[allow(clippy::too_many_arguments)]
/// The line through `a` and `b`, as far as it lies in `r`.
fn across(r: ERect, a: egui::Pos2, b: egui::Pos2) -> Option<[egui::Pos2; 2]> {
    let d = b - a;
    if d.length() < 0.5 {
        return None;
    }
    let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
    for (p, v, min, max) in [(a.x, d.x, r.min.x, r.max.x), (a.y, d.y, r.min.y, r.max.y)] {
        if v.abs() < 1e-6 {
            if p < min || p > max {
                return None;
            }
            continue;
        }
        let (t1, t2) = ((min - p) / v, (max - p) / v);
        lo = lo.max(t1.min(t2));
        hi = hi.min(t1.max(t2));
    }
    (lo < hi).then(|| [a + d * lo, a + d * hi])
}

fn draw_overlays(ctx: &egui::Context, painter: &egui::Painter, vp: ERect, cad: &mut Cad, vi: &ViewInfo, viz: &SnapViz, labels: &mut DimLabels) {
    crate::sketch3d::overlay(painter, cad, vi);
    crate::spline_ui::draw(painter, cad, vi);
    // Plane names
    let waiting = crate::scene::waiting_for_plane(cad);
    for (sel, f, ext) in visible_planes(cad, waiting) {
        let h = ext as f64 * 0.5;
        let corner = vi.to_screen_d(f.to_world(DVec2::new(-h, h)));
        let name = match sel {
            Sel::Plane(p) => p.name().to_string(),
            Sel::Feature(id) => cad.feature_name(id),
            Sel::CompPlane(_, p) => p.name().to_string(),
            _ => continue,
        };
        painter.text(to_pos(corner) + vec2(4.0, 4.0), Align2::LEFT_TOP, name, FontId::proportional(12.0), Color32::from_rgb(40, 60, 110));
    }

    // Flex: the trim planes, and arrows that drag them.
    if let Some(r) = cad.flexing().copied() {
        let y = r.z.cross(r.x);
        let half = r.size * 0.2;
        for (i, (base, dir, depth)) in cad.flex_handles().into_iter().enumerate() {
            let at = base + dir * depth;
            let corner = |u: f64, v: f64| to_pos(vi.to_screen_d(at + r.x * (u * half) + y * (v * half)));
            painter.add(egui::Shape::convex_polygon(vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)], Color32::from_rgba_unmultiplied(200, 80, 160, 24), Stroke::new(1.0, Color32::from_rgb(180, 60, 140))));
            let hot = cad.flex_drag.is_some_and(|d| d.0 == i) || cad.flex_hot == Some(i);
            let col = if hot { Color32::from_rgb(255, 140, 0) } else { Color32::from_rgb(160, 50, 130) };
            let b = vi.to_screen_d(at);
            let u = (vi.to_screen_d(at + dir) - b).normalize_or_zero();
            let n = Vec2::new(-u.y, u.x);
            painter.circle_filled(to_pos(b), 5.0, col);
            painter.add(egui::Shape::convex_polygon(vec![to_pos(b + u * 22.0), to_pos(b + u * 9.0 + n * 6.0), to_pos(b + u * 9.0 - n * 6.0)], col, Stroke::NONE));
            painter.text(to_pos(b + n * 18.0), Align2::CENTER_CENTER, crate::units::len(depth), FontId::proportional(12.5), Color32::from_rgb(90, 20, 70));
        }
        painter.line_segment([to_pos(vi.to_screen_d(r.o + r.z * r.from)), to_pos(vi.to_screen_d(r.o + r.z * r.to))], Stroke::new(1.0, Color32::from_rgb(180, 60, 140)));
    }

    // Section View: the plane, and the arrow that drags it (the side cut away).
    if let Some(s) = cad.eval.section.as_ref().filter(|s| s.dialog && cad.sketch.is_none()) {
        let f = s.frame();
        let (c, half) = s.shown(cad);
        let (x, y) = (f.x.normalize(), f.y.normalize());
        let corner = |u: f64, v: f64| to_pos(vi.to_screen_d(c + x * (u * half) + y * (v * half)));
        let rim = Color32::from_rgb(70, 110, 190);
        painter.add(egui::Shape::convex_polygon(vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)], Color32::from_rgba_unmultiplied(110, 150, 220, 14), Stroke::new(1.4, rim)));
        let (a, b) = (vi.to_screen_d(c), vi.to_screen_d(c + f.normal() * (half * 0.5)));
        let u = (b - a).normalize_or_zero();
        let col = if s.hot { Color32::from_rgb(255, 140, 0) } else { Color32::from_rgb(40, 90, 200) };
        painter.circle_filled(to_pos(a), 4.0, col);
        if u != Vec2::ZERO {
            let n = Vec2::new(-u.y, u.x);
            painter.line_segment([to_pos(a), to_pos(b)], Stroke::new(2.5, col));
            painter.add(egui::Shape::convex_polygon(vec![to_pos(b + u * 14.0), to_pos(b - u * 2.0 + n * 7.0), to_pos(b - u * 2.0 - n * 7.0)], col, Stroke::new(1.0, Color32::from_rgb(20, 40, 100))));
            // Past the tip, clear of the arrow, whichever way it points.
            let at = b + u * 22.0;
            let align = if u.x >= 0.0 { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
            painter.text(to_pos(at), align, crate::units::len(s.offset), FontId::proportional(12.5), Color32::from_rgb(20, 40, 100));
        }
    }

    // Extrude: arrow that drags the depth.
    if let Some((base, dir, depth)) = cad.extrude_handle() {
        let (a, b) = (vi.to_screen_d(base), vi.to_screen_d(base + dir * depth));
        let u = (b - a).normalize_or_zero();
        if u != Vec2::ZERO {
            let col = if cad.handle_hot { Color32::from_rgb(255, 140, 0) } else { Color32::from_rgb(60, 130, 60) };
            let n = Vec2::new(-u.y, u.x);
            painter.line_segment([to_pos(a), to_pos(b)], Stroke::new(2.0, col));
            painter.add(egui::Shape::convex_polygon(vec![to_pos(b + u * 12.0), to_pos(b - u * 4.0 + n * 7.0), to_pos(b - u * 4.0 - n * 7.0)], col, Stroke::new(1.0, Color32::from_rgb(30, 60, 30))));
            painter.text(to_pos(b + u * 12.0 + n * 14.0), Align2::CENTER_CENTER, crate::units::len(depth), FontId::proportional(12.5), Color32::from_rgb(20, 40, 20));
        }
    }

    // Split: number the resulting bodies like the PropertyManager list.
    if let Some(PmState { draft: FeatureKind::Split { remove, .. }, .. }) = &cad.pm {
        for (i, (c, _)) in cad.split_pieces.iter().enumerate() {
            let at = to_pos(vi.to_screen_d(*c));
            let fill = if remove.contains(&i) { Color32::GRAY } else { Color32::from_rgb(30, 90, 220) };
            painter.circle_filled(at, 11.0, fill);
            painter.text(at, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::proportional(13.0), Color32::WHITE);
        }
    }

    // Selected / hovered features: highlight their sketches in part mode handled in 3D.
    let Some(sess) = cad.sketch.clone() else {
        // Dimensions of selected unconsumed sketches are drawn in 3D; show labels too.
        return;
    };
    let Some(sk) = cad.doc.sketch(sess.feature).cloned() else { return };
    let frame = sess.frame;
    let to_s = |p: DVec2| to_pos(vi.to_screen_d(frame.to_world(p)));

    // Points
    for (i, p) in sk.points.iter().enumerate() {
        if p.deleted {
            continue;
        }
        let used = sk.live_entities().any(|(e, _)| sk.entity_points(e).contains(&i));
        if !used && i != mendy_document::sketch::ORIGIN {
            continue;
        }
        let col = if cad.is_selected(Sel::SkPoint(i)) {
            Color32::from_rgb(40, 130, 255)
        } else if cad.hover == Some(Sel::SkPoint(i)) {
            Color32::from_rgb(255, 128, 0)
        } else if sk.report.point_defined.get(i).copied().unwrap_or(true) {
            Color32::BLACK
        } else {
            Color32::from_rgb(0, 30, 230)
        };
        let r = if i == mendy_document::sketch::ORIGIN { 3.5 } else { 3.0 };
        let c = to_s(p.pos);
        if i == mendy_document::sketch::ORIGIN {
            painter.circle_filled(c, r, Color32::from_rgb(200, 30, 30));
        } else {
            painter.circle_filled(c, r, col);
        }
    }

    // Dimension labels, light on a dark view and dark on a light one.
    let dark_view = {
        let p = crate::prefs::get();
        let lum = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
        (lum(p.top) + lum(p.bottom)) / 2.0 < 0.45
    };
    let lost = cad.sketch.as_ref().and_then(|s| cad.lost.get(&s.feature)).cloned();
    for (ci, c) in sk.live_constraints() {
        if !c.kind.is_dimension() {
            continue;
        }
        let Some(mut g) = dim_geometry(&sk, &c.kind, c.label) else { continue };
        if sketch_mode::dim_key(cad, ci).is_some_and(|k| cad.doc.link(k).is_some()) {
            g.text = format!("Σ {}", g.text);
        }
        if c.driven {
            g.text = format!("({})", g.text);
        }
        let pos = to_s(g.text_pos);
        let hovered = cad.hover == Some(Sel::SkConstraint(ci));
        let selected = cad.is_selected(Sel::SkConstraint(ci));
        let col = if sk.report.bad_constraints.contains(&ci) || lost.as_ref().is_some_and(|l| crate::scene::on_lost(&sk, l, &c.kind)) {
            Color32::from_rgb(200, 0, 0)
        } else if selected {
            Color32::from_rgb(20, 110, 255)
        } else if hovered {
            Color32::from_rgb(255, 120, 0)
        } else if dark_view {
            // The color of its lines, on a dark label.
            let c = crate::prefs::dims().to_srgba();
            // A dark color chosen for them is lightened to be read there.
            let k = if 0.3 * c.red + 0.59 * c.green + 0.11 * c.blue < 0.55 { 0.5 } else { 0.0 };
            let up = |x: f32| ((x + (1.0 - x) * k) * 255.0) as u8;
            Color32::from_rgb(up(c.red), up(c.green), up(c.blue))
        } else {
            // The color of its lines, a little darker, on the light label.
            let d = crate::prefs::get().dims.map(|x| (x * 0.8 * 255.0) as u8);
            Color32::from_rgb(d[0], d[1], d[2])
        };
        let galley = painter.layout_no_wrap(g.text.clone(), FontId::proportional(14.0), col);
        let rect = ERect::from_center_size(pos, galley.size() + vec2(6.0, 2.0));
        // Drawn as they are in either theme: they go with the view behind
        // them, not with the panels.
        let kp = crate::theme::keep(painter, rect.expand(1.0));
        let back = if dark_view { Color32::from_rgba_unmultiplied(34, 38, 46, 235) } else { Color32::from_rgba_unmultiplied(238, 242, 248, 245) };
        kp.rect_filled(rect, 2.0, back);
        kp.galley(rect.min + vec2(3.0, 1.0), galley, col);
        labels.0.push((ci, to_rect(rect)));
        // Hovering or selecting shows the dimension's name and equation.
        if hovered || selected {
            if let Some(k) = sketch_mode::dim_key(cad, ci) {
                let mut tip = format!("D{}@{}", k.index, cad.feature_name(k.feature));
                if let Some(e) = cad.doc.link(k) {
                    tip = format!("{tip} = {}", e.trim_start_matches('='));
                }
                let galley = painter.layout_no_wrap(tip, FontId::proportional(12.0), Color32::from_rgb(40, 40, 40));
                let r = ERect::from_min_size(rect.left_bottom() + vec2(0.0, 4.0), galley.size() + vec2(8.0, 4.0));
                painter.rect(r, 2.0, Color32::from_rgb(255, 255, 225), Stroke::new(1.0, Color32::from_rgb(170, 170, 150)), StrokeKind::Inside);
                painter.galley(r.min + vec2(4.0, 2.0), galley, Color32::BLACK);
            }
        }
    }

    // Relation glyphs
    if cad.show_relations {
        let mut count: std::collections::HashMap<usize, usize> = Default::default();
        for (_, c) in sk.live_constraints() {
            let Some(gl) = relation_glyph(&c.kind) else { continue };
            // anchor: the point that is held on something, else the first
            // entity's midpoint or the first point
            let held = match c.kind {
                Constraint::PointOnLine(p, _) | Constraint::PointOnCircle(p, _) | Constraint::Midpoint(p, _) => Some(p),
                _ => None,
            };
            let (anchor, key) = if let Some(p) = held {
                (sk.p(p), p)
            } else if let Some(e) = c.kind.entities().first() {
                let pts = sk.entity_points(*e);
                let m = match sk.entities[*e].kind {
                    EntityKind::Line { a, b } => (sk.p(a) + sk.p(b)) * 0.5,
                    EntityKind::Circle { center, radius } => sk.p(center) + DVec2::new(radius * 0.7, radius * 0.7),
                    _ => sk.p(pts[0]),
                };
                (m, *e + 100_000)
            } else if let Some(p) = c.kind.points().first() {
                (sk.p(*p), *p)
            } else {
                continue;
            };
            let k = count.entry(key).or_insert(0);
            let off = vec2(10.0 + *k as f32 * 16.0, 10.0);
            *k += 1;
            let pos = to_s(anchor) + off;
            let r = ERect::from_center_size(pos, vec2(14.0, 14.0));
            painter.rect(r, 2.0, Color32::from_rgb(220, 245, 220), Stroke::new(1.0, Color32::from_rgb(60, 150, 60)), StrokeKind::Inside);
            painter.text(pos, Align2::CENTER_CENTER, gl, FontId::proportional(10.0), Color32::from_rgb(30, 110, 30));
        }
    }

    // Squares on vertices and midpoints of what is under the cursor.
    for (p, hit) in &viz.marks {
        let c = to_pos(vi.to_screen_d(*p));
        let r = ERect::from_center_size(c, egui::Vec2::splat(if *hit { 10.0 } else { 7.0 }));
        let fill = if *hit { Color32::from_rgb(255, 150, 20) } else { Color32::from_rgb(255, 255, 255) };
        painter.rect(r, 0.0, fill, Stroke::new(1.5, Color32::from_rgb(230, 110, 0)), StrokeKind::Middle);
    }

    // Where a drag will be attached when dropped.
    if let (Some(p), true) = (cad.drag_mark, sess.drag.is_some()) {
        let r = ERect::from_center_size(to_pos(vi.to_screen_d(p)), egui::Vec2::splat(11.0));
        painter.rect(r, 0.0, Color32::from_rgb(255, 225, 80), Stroke::new(1.5, Color32::from_rgb(190, 130, 0)), StrokeKind::Middle);
    }

    // Snap feedback + inference lines
    if let Some(cur) = viz.pos {
        let cs = to_s(cur);
        // Inference lines run across the view: yellow where the cursor only
        // lines up, blue where a relation will be added.
        for (a, b) in &viz.inference {
            if let Some(ends) = across(vp, to_s(*a), to_s(*b)) {
                painter.add(egui::Shape::dashed_line(&ends, Stroke::new(1.8, Color32::from_rgb(235, 150, 0)), 4.0, 3.0));
            }
        }
        if let Some((a, b)) = viz.relation {
            if let Some(ends) = across(vp, to_s(a), to_s(b)) {
                painter.add(egui::Shape::dashed_line(&ends, Stroke::new(1.8, Color32::from_rgb(0, 110, 225)), 4.0, 3.0));
            }
        }
        let glyph = match (viz.snap, viz.rel) {
            (_, Some(AutoRel::Horizontal)) => Some("—"),
            (_, Some(AutoRel::Vertical)) => Some("|"),
            (_, Some(AutoRel::Tangent)) => Some("T"),
            (_, Some(AutoRel::Perpendicular)) => Some("L"),
            (Some(s), _) => s.glyph(),
            _ => None,
        };
        let drawing = cad.xform.placing(sess.tool) || !matches!(sess.tool, SketchTool::Select | SketchTool::SmartDim | SketchTool::Trim | SketchTool::Fillet | SketchTool::Offset | SketchTool::Convert | SketchTool::Mirror | SketchTool::Chamfer | SketchTool::Extend | SketchTool::SplitEnt | SketchTool::Segment | SketchTool::Xform(_));
        if drawing {
            if let Some(g) = glyph {
                // Beside the tool's own icon.
                let r = ERect::from_min_size(cs + vec2(crate::cursor::AT.x + crate::cursor::SIZE + 4.0, 14.0), vec2(16.0, 16.0));
                painter.rect(r, 2.0, Color32::from_rgb(255, 240, 150), Stroke::new(1.0, Color32::from_rgb(180, 150, 30)), StrokeKind::Inside);
                painter.text(r.center(), Align2::CENTER_CENTER, g, FontId::proportional(11.0), Color32::from_rgb(90, 70, 0));
            }
            // Live length/radius readout
            if let Some((first, _)) = sess.ts.clicks.first() {
                let txt = match sess.tool {
                    SketchTool::Line | SketchTool::Centerline => Some(format!("L = {}", fmt_mm(first.distance(cur)))),
                    SketchTool::Circle => Some(format!("R = {}", fmt_mm(first.distance(cur)))),
                    SketchTool::CornerRect => Some(format!("{} × {}", fmt_mm((cur - *first).x.abs()), fmt_mm((cur - *first).y.abs()))),
                    SketchTool::CenterRect => Some(format!("{} × {}", fmt_mm((cur - *first).x.abs() * 2.0), fmt_mm((cur - *first).y.abs() * 2.0))),
                    SketchTool::Arc => Some(format!("A = {}°", crate::units::now().angle(sess.ts.arc_sweep.to_degrees().abs()))),
                    _ => None,
                };
                if let Some(t) = txt {
                    painter.text(cs + vec2(14.0, -18.0), Align2::LEFT_BOTTOM, t, FontId::proportional(12.0), Color32::from_rgb(160, 90, 0));
                }
            }
        }
        // Smart Dimension preview
        if sess.tool == SketchTool::SmartDim && !sess.ts.dim_picks.is_empty() {
            if let Some(c) = sketch_mode::dim_for(&sk, &sess.ts.dim_picks, cur) {
                if let Some(g) = dim_geometry(&sk, &c, cur) {
                    for (a, b) in &g.lines {
                        painter.line_segment([to_s(*a), to_s(*b)], Stroke::new(1.0, Color32::from_rgb(255, 120, 0)));
                    }
                    painter.text(to_s(g.text_pos), Align2::CENTER_CENTER, g.text, FontId::proportional(14.0), Color32::from_rgb(255, 120, 0));
                }
            }
        }
    }

    // Box selection rectangle
    if let Some(DragState::Box { start }) = sess.drag {
        if let Some(cur) = ctx.pointer_latest_pos() {
            let r = ERect::from_two_pos(to_pos(start), cur);
            painter.rect(r, 0.0, Color32::from_rgba_unmultiplied(60, 140, 255, 30), Stroke::new(1.0, Color32::from_rgb(60, 140, 255)), StrokeKind::Inside);
        }
    }
    let _ = vp;
}

/// View ▸ Display: the styles and Perspective.
pub fn display_menu(ui: &mut egui::Ui, cad: &mut Cad) {
    crate::icons::submenu(ui, Icon::Style(cad.display), "Display", |ui| {
        crate::icons::display_styles(ui, &mut cad.display);
        ui.separator();
        crate::icons::menu_check(ui, &mut cad.perspective, Icon::Perspective, "Perspective");
    });
}

/// What can be hidden and shown; `word` goes before each name.
fn hide_show(ui: &mut egui::Ui, cad: &mut Cad, word: &str) {
    use crate::icons::{Badge, menu_check};
    menu_check(ui, &mut cad.show_planes, Icon::Plane, &format!("{word}Planes"));
    menu_check(ui, &mut cad.show_ref_planes, Icon::Badged(&Icon::Plane, Badge::Plus), &format!("{word}Created Planes"));
    crate::prefs::show_items(ui, word);
    if cad.eval.section.is_some() {
        crate::prefs::section_items(ui);
    }
    menu_check(ui, &mut cad.show_relations, Icon::Relations, &format!("{word}Sketch Relations"));
    crate::dim_tags::menu(ui, cad, &format!("{word}Feature Dimensions"));
}

fn heads_up_toolbar(ctx: &egui::Context, vp: ERect, cad: &mut Cad) {
    egui::Area::new("headsup".into()).fixed_pos(pos2(vp.center().x - 146.0, vp.top() + 6.0)).order(egui::Order::Background).show(ctx, |ui| {
        egui::Frame::new().fill(Color32::from_rgba_unmultiplied(250, 250, 252, 225)).corner_radius(4).stroke(Stroke::new(1.0, Color32::from_rgb(200, 204, 210))).inner_margin(egui::Margin::symmetric(4, 2)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if icon_button(ui, Icon::Fit, 20.0, None, false, true, "Zoom to Fit (F)").clicked() {
                    cad.view_requests.push(ViewRequest::Fit);
                }
                if icon_button(ui, Icon::Section, 20.0, None, cad.eval.section.is_some(), true, "Section View").clicked() {
                    cad.eval.toggle_section();
                }
                if cad.eval.section.is_some() {
                    let mut p = crate::prefs::get();
                    if icon_button(ui, Icon::Badged(&Icon::Section, crate::icons::Badge::Eye), 20.0, None, p.section_rest, true, "Show the Part Cut Away").clicked() {
                        p.section_rest = !p.section_rest;
                        let _ = crate::prefs::set(p);
                    }
                }
                if icon_button(ui, Icon::PrevView, 20.0, None, false, true, "Previous View").clicked() {
                    cad.view_requests.push(ViewRequest::Previous);
                }
                ui.separator();
                let r = icon_button(ui, Icon::ViewCube, 20.0, None, cad.orientation_popup, true, "View Orientation (Space)");
                if r.clicked() {
                    cad.orientation_popup = !cad.orientation_popup;
                }
                let r = icon_button(ui, Icon::Display, 20.0, None, false, true, "Display Style");
                egui::Popup::menu(&r).show(|ui| {
                    crate::icons::display_styles(ui, &mut cad.display);
                    ui.separator();
                    crate::icons::menu_check(ui, &mut cad.perspective, Icon::Perspective, "Perspective");
                });
                let r = icon_button(ui, Icon::Eye, 20.0, None, false, true, "Hide/Show Items");
                egui::Popup::menu(&r).show(|ui| {
                    hide_show(ui, cad, "View ");
                });
                crate::looks_ui::toolbar(ui, cad);
            });
        });
    });
}

fn confirmation_corner(ctx: &egui::Context, vp: ERect, cad: &mut Cad) {
    let in_sketch = cad.sketch.is_some();
    let in_pm = cad.pm.is_some();
    if (cad.sim.edit.is_some() || cad.cam.edit.is_some()) && !in_sketch && !in_pm {
        egui::Area::new("confirm".into()).fixed_pos(pos2(vp.right() - 80.0, vp.top() + 6.0)).order(egui::Order::Background).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, Icon::Check, 30.0, None, false, true, "OK").clicked() {
                    if cad.cam.edit.is_some() { crate::cam::accept(cad) } else { crate::sim::accept(cad) }
                }
                if icon_button(ui, Icon::Cross, 30.0, None, false, true, "Cancel").clicked() {
                    cad.sim.edit = None;
                    cad.cam.edit = None;
                }
            });
        });
        return;
    }
    if !in_sketch && !in_pm {
        // A part or subassembly opened from an assembly: the way back, as
        // Edit Component in SolidWorks.
        let back = cad.asm.as_ref().and_then(|a| a.way_back().map(String::from));
        if crate::assembly::layout::active(cad) {
            egui::Area::new("confirm".into()).fixed_pos(pos2(vp.right() - 44.0, vp.top() + 6.0)).order(egui::Order::Background).show(ctx, |ui| {
                if icon_button(ui, Icon::Cross, 30.0, None, false, true, "Cancel").clicked() {
                    crate::assembly::layout::close(cad);
                }
            });
            return;
        }
        if let Some(back) = back.filter(|_| !cad.in_drawing && !cad.home) {
            // Once something was done to it, a way back without that.
            let cross = !cad.undo.is_empty() || cad.asm.as_ref().is_some_and(|a| a.editing.is_none() && a.can_undo());
            egui::Area::new("confirm".into()).fixed_pos(pos2(vp.right() - if cross { 80.0 } else { 44.0 }, vp.top() + 6.0)).order(egui::Order::Background).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if icon_button(ui, Icon::Assembly, 30.0, None, true, true, &format!("Return to {back} (exit Edit Part)")).clicked() {
                        crate::assembly::leave(cad, false);
                    }
                    if cross && icon_button(ui, Icon::Cross, 30.0, None, false, true, &format!("Return to {back} without the changes")).clicked() {
                        crate::assembly::leave(cad, true);
                    }
                });
            });
        }
        return;
    }
    egui::Area::new("confirm".into()).fixed_pos(pos2(vp.right() - 80.0, vp.top() + 6.0)).order(egui::Order::Background).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if in_pm {
                if icon_button(ui, Icon::Check, 30.0, None, false, true, "OK").clicked() {
                    commands::ok_pm(cad);
                }
                if icon_button(ui, Icon::Cross, 30.0, None, false, true, "Cancel").clicked() {
                    commands::cancel_pm(cad);
                }
            } else if cad.sketch.as_ref().is_some_and(|s| s.tool.waits()) {
                // For the tool that is open, as in the PropertyManager.
                let pending = cad.sketch.as_ref().is_some_and(|s| s.ts.pending());
                if icon_button(ui, Icon::Check, 30.0, None, false, true, "OK").clicked() {
                    if pending {
                        sketch_mode::apply_tool(cad);
                    } else {
                        set_tool(cad, SketchTool::Select);
                    }
                }
                if icon_button(ui, Icon::Cross, 30.0, None, false, true, "Cancel").clicked() {
                    set_tool(cad, SketchTool::Select);
                    cad.selection.clear();
                }
            } else {
                if icon_button(ui, Icon::ExitSketch, 30.0, None, false, true, "Exit Sketch").clicked() {
                    commands::exit_sketch(cad, true);
                }
                if icon_button(ui, Icon::Cross, 30.0, None, false, true, "Exit Sketch without saving changes").clicked() {
                    commands::exit_sketch(cad, false);
                }
            }
        });
    });
}

/// While something is isolated, or the hidden components are shown: the way out, at the upper right of the view
/// (under the confirmation corner when that is there).
fn isolate_corner(ctx: &egui::Context, vp: ERect, cad: &mut Cad) {
    let busy = cad.in_assembly() && cad.asm.as_ref().is_some_and(|a| a.busy());
    let hidden = crate::assembly::showing_hidden(cad);
    if cad.home || cad.in_drawing || busy || !(hidden || cad.is_isolated()) {
        return;
    }
    let corner = cad.sketch.is_some() || cad.pm.is_some() || cad.asm.as_ref().is_some_and(|a| a.way_back().is_some());
    // The toolbar in the middle comes close in a narrow view.
    let low = corner || vp.width() < 620.0;
    let at = pos2(vp.right() - 8.0, vp.top() + if low { 46.0 } else { 6.0 });
    egui::Area::new("exit_isolate".into()).pivot(Align2::RIGHT_TOP).fixed_pos(at).order(egui::Order::Background).show(ctx, |ui| {
        let (name, tip) = if hidden { ("Exit Show-Hidden", "Back to the components that are shown, with those you clicked") } else { ("Exit Isolate", "Show again what was shown before Isolate") };
        let text = egui::RichText::new(name).color(Color32::from_rgb(40, 44, 52));
        let b = egui::Button::new(text).fill(Color32::from_rgba_unmultiplied(250, 250, 252, 235)).stroke(Stroke::new(1.0, Color32::from_rgb(200, 204, 210))).corner_radius(4).min_size(vec2(0.0, 28.0));
        if ui.add(b).on_hover_text(tip).clicked() {
            if hidden { crate::assembly::exit_show_hidden(cad) } else { cad.exit_isolate() }
        }
    });
}

/// The reference triad. On a printer's bed (`bed`) it shows the bed's axes,
/// as the printer and the slicer name them: X, Y toward the back, Z up.
fn triad(painter: &egui::Painter, vp: ERect, vi: &ViewInfo, bed: bool) {
    let o = pos2(vp.left() + 48.0, vp.bottom() - 48.0);
    let inv = vi.rot.inverse();
    let (y, z) = if bed { (Vec3::NEG_Z, Vec3::Y) } else { (Vec3::Y, Vec3::Z) };
    let mut axes = [(Vec3::X, Color32::from_rgb(220, 40, 40), "X"), (y, Color32::from_rgb(40, 170, 40), "Y"), (z, Color32::from_rgb(40, 80, 230), "Z")];
    // Draw far axes first.
    axes.sort_by(|a, b| (inv * a.0).z.total_cmp(&(inv * b.0).z));
    for (a, c, l) in axes {
        let v = inv * a;
        let tip = o + vec2(v.x, -v.y) * 30.0;
        painter.line_segment([o, tip], Stroke::new(2.5, c));
        painter.text(tip + vec2(v.x, -v.y) * 8.0, Align2::CENTER_CENTER, l, FontId::proportional(11.0), c);
    }
}

/// A button of the Orientation window: its icon, then its name.
fn view_button(ui: &mut egui::Ui, icon: Icon, text: &str) -> bool {
    let r = ui.add(egui::Button::new(format!("      {text}")).min_size(vec2(96.0, 24.0)));
    paint(ui.painter(), ERect::from_center_size(pos2(r.rect.left() + 14.0, r.rect.center().y), vec2(16.0, 16.0)), icon, true);
    r.clicked()
}

fn popups(ctx: &egui::Context, cad: &mut Cad, vi: &ViewInfo) {
    crate::field_eq::popup(ctx, cad);
    crate::looks_ui::drag_drop(ctx, cad, vi);
    crate::hardware::drag_drop(ctx, cad, vi);
    crate::plugins::library::drag_drop(ctx, cad, vi);
    crate::plugins::shelf::window(ctx, cad);
    crate::photo::window(ctx, cad, vi);
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::mcp::window(ctx, cad);
        crate::ai::window(ctx, cad);
        crate::ai::attach::window(ctx, cad, vi);
    }
    if cad.orientation_popup {
        let mut open = true;
        egui::Window::new("Orientation").open(&mut open).collapsible(false).resizable(false).pivot(Align2::RIGHT_TOP).default_pos(pos2(vi.viewport.max.x - 12.0, vi.viewport.min.y + 50.0)).show(ctx, |ui| {
            let mut on = crate::prefs::get().view_selector;
            if ui.checkbox(&mut on, "View Selector").on_hover_text("The cube around the model: click a face, an edge or a corner to look from there (Ctrl+Space: the cube alone)").changed() {
                let _ = crate::prefs::set(crate::prefs::Prefs { view_selector: on, ..crate::prefs::get() });
            }
            egui::Grid::new("views").show(ui, |ui| {
                let mut b = |ui: &mut egui::Ui, v: StdView| {
                    if view_button(ui, v.icon(), v.label()) {
                        cad.view_requests.push(ViewRequest::Std(v));
                        cad.orientation_popup = false;
                    }
                };
                b(ui, StdView::Front);
                b(ui, StdView::Back);
                b(ui, StdView::Top);
                ui.end_row();
                b(ui, StdView::Left);
                b(ui, StdView::Right);
                b(ui, StdView::Bottom);
                ui.end_row();
                b(ui, StdView::Isometric);
                b(ui, StdView::Trimetric);
                if view_button(ui, Icon::NormalTo, "Normal To") {
                    if let Some(f) = crate::part_mode::normal_to_target(cad) {
                        cad.view_requests.push(ViewRequest::NormalToggle(f));
                    }
                    cad.orientation_popup = false;
                }
                ui.end_row();
            });
            named_views(ui, cad, vi);
        });
        if !open {
            cad.orientation_popup = false;
        }
    }
    if let Some(at) = cad.shortcut_bar {
        let mut close = false;
        egui::Area::new("shortcutbar".into()).fixed_pos(to_pos(at)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if cad.sketch.is_some() {
                        for (i, t) in [(Icon::SmartDim, SketchTool::SmartDim), (Icon::Line, SketchTool::Line), (Icon::Centerline, SketchTool::Centerline), (Icon::Rect, SketchTool::CornerRect), (Icon::CenterRect, SketchTool::CenterRect), (Icon::Circle, SketchTool::Circle), (Icon::Arc, SketchTool::Arc), (Icon::Slot, SketchTool::Slot), (Icon::Spline, SketchTool::Spline), (Icon::Point, SketchTool::Point), (Icon::TangentArc, SketchTool::TangentArc), (Icon::SkFillet, SketchTool::Fillet), (Icon::Trim, SketchTool::Trim), (Icon::Convert, SketchTool::Convert), (Icon::Offset, SketchTool::Offset)] {
                            if icon_button(ui, i, 22.0, None, false, true, t.label()).clicked() {
                                set_tool(cad, t);
                                close = true;
                            }
                        }
                    } else {
                        if icon_button(ui, Icon::Sketch, 22.0, None, false, true, "Sketch").clicked() {
                            sketch_button(cad);
                            close = true;
                        }
                        for (i, c) in [(Icon::Extrude, CadCmd::ExtrudeBoss), (Icon::Revolve, CadCmd::RevolveBoss), (Icon::Cut, CadCmd::ExtrudeCut), (Icon::Hole, CadCmd::HoleWizard), (Icon::Fillet, CadCmd::Fillet), (Icon::Chamfer, CadCmd::Chamfer), (Icon::Shell, CadCmd::Shell), (Icon::Split, CadCmd::Split), (Icon::CopyBody, CadCmd::CopyBody), (Icon::Mirror, CadCmd::Mirror), (Icon::LinearPattern, CadCmd::LinearPattern), (Icon::CircularPattern, CadCmd::CircularPattern)] {
                            if icon_button(ui, i, 22.0, None, false, cad.pm.is_none(), c.title()).clicked() {
                                commands::start_command(cad, c);
                                close = true;
                            }
                        }
                    }
                });
            });
        });
        if close || ctx.input(|i| i.pointer.any_click()) && ctx.pointer_latest_pos().is_some_and(|p| p.distance(to_pos(at)) > 400.0) {
            cad.shortcut_bar = None;
        }
    }
    crate::prefs_ui::window(ctx, cad);
    crate::import_ui::window(ctx, cad);
    crate::import_ui::convert_window(ctx, cad);
    crate::plugins::window(ctx, cad);
    crate::prompt::window(ctx, cad);
    crate::prompt::confirm_delete(ctx, cad);
    loading_window(ctx, cad);
    crate::stored::window(ctx, cad);
    crate::stored::name_window(ctx, cad);
    crate::donate::window(ctx, cad);
    crate::print::window(ctx, cad);
    crate::about::window(ctx, cad);
    crate::about::shortcuts(ctx, cad);
    crate::shortcuts::window(ctx, cad);
}

/// On-screen numeric input (Options ▸ Sketch): beside the cursor while an
/// entity is drawn, its size as it is now. A number typed goes into the box,
/// Tab moves to the next, Enter makes the entity that size and Escape
/// leaves the boxes to the mouse again.
fn numeric_box(ctx: &egui::Context, cad: &mut Cad, vi: &ViewInfo) {
    if !crate::prefs::get().numeric_input {
        return;
    }
    let Some(sess) = cad.sketch.as_ref() else { return };
    let Some(fields) = sketch_mode::numeric_fields(cad) else { return };
    let mut ts = sess.ts.clone();
    let shown = |i: usize| {
        let (_, v, angle) = fields[i];
        if angle { crate::scene::fmt_num((v * 100.0).round() / 100.0) } else { crate::units::now().len(v) }
    };
    // Where the cursor is (it stays while the keys are used).
    let at_id = egui::Id::new("numeric_at");
    let at = vi.cursor.filter(|c| vi.viewport.contains(*c)).or_else(|| ctx.data(|d| d.get_temp::<Vec2>(at_id)));
    let Some(at) = at else { return };
    ctx.data_mut(|d| d.insert_temp(at_id, at));
    let mut typing = ts.typed.iter().any(Option::is_some);
    let mut caret = false;
    // A number starts it, when no other box has the keys.
    if !typing && !ctx.egui_wants_keyboard_input() {
        let t: String = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.clone()) } else { None }).collect());
        if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-')) {
            ts.typed_field = 0;
            ts.typed[0] = Some(t);
            (typing, caret) = (true, true);
        }
    }
    let ids: Vec<egui::Id> = (0..fields.len()).map(|i| egui::Id::new(("numeric", i))).collect();
    let mut select = None;
    let mut enter = false;
    if typing {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            ts.typed = Default::default();
            ctx.memory_mut(|m| ids.iter().for_each(|id| m.surrender_focus(*id)));
            typing = false;
        } else if fields.len() > 1 && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
            ts.typed_field = (ts.typed_field + 1) % fields.len();
            let k = ts.typed_field;
            if ts.typed[k].is_none() {
                ts.typed[k] = Some(shown(k));
            }
            select = Some(k);
        }
    }
    let area = vi.viewport;
    let pos = (at + Vec2::new(22.0, 22.0)).clamp(area.min + 4.0, (area.max - Vec2::new(190.0, 70.0)).max(area.min + 4.0));
    egui::Area::new("numeric".into()).fixed_pos(to_pos(pos)).order(egui::Order::Foreground).interactable(typing).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            for (i, (name, _, angle)) in fields.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([62.0, 18.0], egui::Label::new(*name));
                    let unit = if *angle { "°" } else { crate::units::sym() };
                    if typing {
                        let mut text = ts.typed[i].clone().unwrap_or_else(|| shown(i));
                        let r = ui.add(egui::TextEdit::singleline(&mut text).id(ids[i]).desired_width(76.0).font(FontId::monospace(13.0)).lock_focus(true));
                        crate::screen_keys::hint(&r, "0");
                        if r.changed() {
                            ts.typed[i] = Some(text.clone());
                            ts.typed_field = i;
                        }
                        if r.gained_focus() {
                            ts.typed_field = i;
                        }
                        if i == ts.typed_field && !r.has_focus() && !r.lost_focus() {
                            r.request_focus();
                        }
                        if r.lost_focus() && ui.input(|x| x.key_pressed(egui::Key::Enter)) {
                            enter = true;
                        }
                        // The caret after what was typed first; all of a box
                        // Tab goes to, to type over.
                        if caret && i == 0 || select == Some(i) {
                            let n = text.chars().count();
                            let mut st = egui::TextEdit::load_state(ui.ctx(), ids[i]).unwrap_or_default();
                            let from = if select == Some(i) { 0 } else { n };
                            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(from), egui::text::CCursor::new(n))));
                            egui::TextEdit::store_state(ui.ctx(), ids[i], st);
                        }
                    } else {
                        ui.add_sized([76.0, 18.0], egui::Label::new(egui::RichText::new(shown(i)).monospace()));
                    }
                    ui.label(unit);
                });
            }
        });
    });
    if enter {
        // Only numbers of the right kind make it.
        let values = sketch_mode::typed_values(cad.sketch.as_ref().unwrap().tool, &ts);
        let bad = ts.typed.iter().zip(values).any(|(t, v)| t.is_some() && v.is_none());
        if bad {
            cad.set_status("Type a number greater than zero (an angle may be any number).");
        } else {
            ts.typed_enter = true;
        }
    }
    let s = cad.sketch.as_mut().unwrap();
    if s.ts.clicks == ts.clicks {
        (s.ts.typed, s.ts.typed_field, s.ts.typed_enter) = (ts.typed, ts.typed_field, s.ts.typed_enter || ts.typed_enter);
    }
}

fn modify_box(ctx: &egui::Context, cad: &mut Cad, vi: &ViewInfo) {
    let Some(sess) = cad.sketch.clone() else { return };
    let Some((ci, mut text)) = sess.modify.clone() else { return };
    let Some(c) = cad.doc.sketch(sess.feature).and_then(|sk| sk.constraints.get(ci)).cloned() else { return };
    let angle = matches!(c.kind, Constraint::Angle { .. });
    let unit = if angle { "deg" } else { crate::units::sym() };
    let title = sketch_mode::dim_key(cad, ci).map(|k| format!("D{}@{}", k.index, cad.feature_name(k.feature))).unwrap_or_default();
    // Beside the dimension, but inside the graphics area.
    let area = vi.viewport;
    let pos = vi.to_screen_d(sess.frame.to_world(c.label)) + Vec2::new(20.0, 10.0);
    let pos = pos.clamp(area.min + 4.0, (area.max - Vec2::new(250.0, 92.0)).max(area.min + 4.0));
    let mut apply = false;
    let mut close = false;
    let mut create: Option<String> = None;
    egui::Area::new("modify".into()).fixed_pos(to_pos(pos)).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Modify").strong());
                ui.label(egui::RichText::new(title.as_str()).weak());
            });
            let mut edit_id = None;
            let (mut held, mut typed) = (false, false);
            ui.horizontal(|ui| {
                let resp = ui.add(egui::TextEdit::singleline(&mut text).desired_width(200.0).font(FontId::monospace(14.0)));
                crate::screen_keys::hint(&resp, "0");
                edit_id = Some(resp.id);
                held = resp.has_focus() && !resp.gained_focus();
                typed = resp.changed();
                if !resp.has_focus() && !resp.lost_focus() {
                    resp.request_focus();
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply = true;
                }
                ui.label(unit);
            });
            ui.horizontal(|ui| {
                if icon_button(ui, Icon::Check, 18.0, None, false, true, "Save the current value and exit").clicked() {
                    apply = true;
                }
                if icon_button(ui, Icon::Cross, 18.0, None, false, true, "Restore the original value and exit").clicked() {
                    close = true;
                }
            });
            if let Some(expr) = sketch_mode::equation_part(&text).map(|e| e.to_string()) {
                ui.separator();
                let pick = crate::equations_ui::equation_menu(ui, cad, &expr, &title, if angle { "deg" } else { "mm" });
                if let Some(new) = pick.expr {
                    text = format!("={new}");
                    cad.modify_caret_end = true;
                }
                create = pick.create;
            }
            // Select the old value on opening; caret to the end after inserting.
            if let (Some(id), true) = (edit_id, cad.modify_select_all || cad.modify_caret_end) {
                let n = text.chars().count();
                let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                // Getting the focus, and what the input method says when it is
                // turned on, drop the selection. So it is made again until the
                // user does something.
                let used = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::Text(_) | egui::Event::PointerButton { pressed: true, .. })));
                if typed || held && used {
                    cad.modify_select_all = false;
                }
                if cad.modify_select_all || cad.modify_caret_end {
                    let from = if cad.modify_select_all { 0 } else { n };
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(from), egui::text::CCursor::new(n))));
                    egui::TextEdit::store_state(ui.ctx(), id, st);
                }
                cad.modify_caret_end = false;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
        });
    });
    if let Some(name) = create {
        // New global variable holding the dimension's present value.
        cad.checkpoint();
        let source = crate::scene::fmt_num(c.kind.display_value().unwrap_or(0.0));
        text = format!("=\"{name}\"");
        cad.doc.globals.push(mendy_document::equation::GlobalVar { name, kind: mendy_document::equation::VarKind::Number, source, comment: String::new() });
        cad.modify_caret_end = true;
    }
    if apply {
        if let Some(expr) = sketch_mode::equation_part(&text).map(|e| e.to_string()) {
            if expr.is_empty() {
                cad.set_status("Type an equation after the = sign.");
            } else {
                close |= sketch_mode::apply_equation(cad, ci, &expr);
            }
        } else {
            match if angle { eval_expr(&text) } else { crate::units::parse(&text) } {
                Some(v) if v > 0.0 => {
                    if sketch_mode::apply_modify(cad, ci, v) {
                        cad.eq_errors = cad.doc.apply_equations();
                    }
                    close = true;
                }
                _ => cad.set_status("Enter a positive number, or an equation that starts with =."),
            }
        }
    }
    if let Some(s) = &mut cad.sketch {
        s.modify = if close { None } else { Some((ci, text)) };
    }
}

/// Tiny arithmetic evaluator for the Modify box (+ - * / and parentheses).
pub fn eval_expr(s: &str) -> Option<f64> {
    let s = &crate::lang::typed(s);
    fn expr(t: &[char], i: &mut usize) -> Option<f64> {
        let mut v = term(t, i)?;
        while *i < t.len() && (t[*i] == '+' || t[*i] == '-') {
            let op = t[*i];
            *i += 1;
            let r = term(t, i)?;
            v = if op == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn term(t: &[char], i: &mut usize) -> Option<f64> {
        let mut v = factor(t, i)?;
        while *i < t.len() && (t[*i] == '*' || t[*i] == '/') {
            let op = t[*i];
            *i += 1;
            let r = factor(t, i)?;
            v = if op == '*' { v * r } else { v / r };
        }
        Some(v)
    }
    fn factor(t: &[char], i: &mut usize) -> Option<f64> {
        if *i < t.len() && t[*i] == '(' {
            *i += 1;
            let v = expr(t, i)?;
            if *i < t.len() && t[*i] == ')' {
                *i += 1;
            }
            return Some(v);
        }
        if *i < t.len() && t[*i] == '-' {
            *i += 1;
            return factor(t, i).map(|v| -v);
        }
        let start = *i;
        while *i < t.len() && (t[*i].is_ascii_digit() || t[*i] == '.') {
            *i += 1;
        }
        t[start..*i].iter().collect::<String>().parse().ok()
    }
    let t: Vec<char> = s.chars().filter(|c| !c.is_whitespace() && *c != 'm').collect();
    let mut i = 0;
    let v = expr(&t, &mut i)?;
    (i == t.len()).then_some(v)
}

/// The views saved by name, under the standard ones; New View saves the one
/// on the screen (SolidWorks: View Orientation > New View).
fn named_views(ui: &mut egui::Ui, cad: &mut Cad, vi: &ViewInfo) {
    ui.separator();
    let views = cad.views().to_vec();
    let mut gone = None;
    for (i, v) in views.iter().enumerate() {
        let r = ui.add(egui::Button::new(&v.name).min_size(vec2(232.0, 22.0)));
        if r.clicked() {
            let [x, y, z, w] = v.rot;
            cad.view_requests.push(ViewRequest::Saved(Vec3::from_array(v.target), Quat::from_xyzw(x, y, z, w).normalize(), v.scale));
            cad.orientation_popup = false;
        }
        r.on_hover_text("Right-click to update or delete").context_menu(|ui| {
            if ui.button("Update to This View").clicked() {
                cad.checkpoint();
                if let Some(x) = cad.views_mut().get_mut(i) {
                    x.rot = vi.rot.to_array();
                    x.target = vi.target.to_array();
                    x.scale = vi.scale;
                }
                ui.close();
            }
            if ui.button("Delete").clicked() {
                gone = Some(i);
                ui.close();
            }
        });
    }
    if let Some(i) = gone {
        cad.checkpoint();
        cad.views_mut().remove(i);
    }
    let mut done = None;
    match &mut cad.new_view {
        None => {
            if ui.button("New View...").on_hover_text("Saves the view on the screen under a name, with the part.").clicked() {
                cad.new_view = Some(format!("View {}", views.len() + 1));
            }
        }
        Some(name) => {
            ui.horizontal(|ui| {
                ui.label("View name:");
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(120.0));
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("OK").clicked() || enter {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        }
    }
    match (done, cad.new_view.take()) {
        (Some(true), Some(name)) => {
            let name = name.trim().to_string();
            if name.is_empty() {
                cad.set_status("Give the view a name.");
                cad.new_view = Some(name);
            } else {
                cad.checkpoint();
                let v = mendy_document::NamedView { name: name.clone(), rot: vi.rot.to_array(), target: vi.target.to_array(), scale: vi.scale };
                match cad.views().iter().position(|x| x.name == name) {
                    Some(i) => cad.views_mut()[i] = v,
                    None => cad.views_mut().push(v),
                }
                cad.set_status(format!("View \"{name}\" saved"));
            }
        }
        (None, keep) => cad.new_view = keep,
        _ => {}
    }
}

/// Measure from the shortcut menu, starting with what was clicked.
fn measure_item(cad: &mut Cad, hit: Sel, item: &mut dyn FnMut(&str) -> bool) {
    if cad.pm.is_none() && cad.sketch.is_none() && !cad.eval.measure && item("Measure") {
        if !cad.selection.contains(&hit) {
            cad.selection = vec![hit];
        }
        cad.eval.measure = true;
    }
}

fn context_menu(ctx: &egui::Context, cad: &mut Cad, vi: &ViewInfo) {
    let Some((at, hit)) = cad.context_menu else { return };
    let mut close = false;
    let mut chose_sub = false;
    let resp = egui::Area::new("ctxmenu".into()).fixed_pos(to_pos(at)).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(160.0);
            let mut item = |ui: &mut egui::Ui, l: &str| -> bool {
                let c = crate::icons::menu_item(ui, l).clicked();
                if c {
                    close = true;
                }
                c
            };
            if can_comment() && item(ui, "Add Comment for AI...") {
                #[cfg(not(target_arch = "wasm32"))]
                crate::ai::attach::start(cad, vi, at, hit);
            }
            if can_comment() {
                ui.separator();
            }
            // The faces under the cursor, the hidden ones too.
            if !cad.menu_faces.is_empty() && cad.sketch.is_none() && item(ui, "Select Other") {
                cad.select_other = Some((at, cad.menu_faces.clone()));
            }
            // The feature that made the face or edge: edit it from here.
            let owner = cad.traced.filter(|_| matches!(hit, Some(Sel::Face(_) | Sel::Edge(_))) && cad.traced_for.is_some_and(|t| Some(t.0) == hit));
            if let Some(id) = owner.filter(|_| cad.pm.is_none() && cad.sketch.is_none()) {
                ui.label(egui::RichText::new(cad.feature_name(id)).strong());
                if item(ui, "Edit Feature") {
                    commands::edit_feature(cad, id);
                }
                if let Some(s) = cad.doc.get(id).and_then(|f| f.kind.sketch_input()).filter(|s| cad.doc.get(*s).is_some()) {
                    if item(ui, "Edit Sketch") {
                        commands::edit_sketch(cad, s);
                    }
                }
                ui.separator();
            }
            // A face of another component of the assembly.
            if let Some((_, c, n)) = cad.context_ghost.filter(|_| hit.is_none() && cad.pm.is_none() && cad.sketch.is_none()) {
                ui.label(egui::RichText::new("Face of another component").weak());
                if item(ui, "Sketch") {
                    commands::sketch_on_other(cad, c, n, AfterSketch::None);
                }
                if item(ui, "Normal To") {
                    cad.view_requests.push(ViewRequest::NormalToggle(mendy_document::Frame::from_normal(c, n)));
                }
            }
            match hit {
                Some(Sel::Face(f)) => {
                    let planar = cad.out.faces.get(f).is_some_and(|x| x.planar);
                    measure_item(cad, Sel::Face(f), &mut |t| item(ui, t));
                    if planar && item(ui, "Sketch") {
                        let r = cad.out.faces[f].face_ref();
                        commands::start_sketch(cad, PlaneRef::Face(r), AfterSketch::None);
                    }
                    if planar && item(ui, "Normal To") {
                        cad.view_requests.push(ViewRequest::NormalToggle(cad.out.faces[f].frame()));
                    }
                    if item(ui, "Fillet") {
                        cad.selection = vec![Sel::Face(f)];
                        commands::start_command(cad, CadCmd::Fillet);
                    }
                    if item(ui, "Shell (remove this face)") {
                        cad.selection = vec![Sel::Face(f)];
                        commands::start_command(cad, CadCmd::Shell);
                    }
                    if let Some(b) = cad.out.faces.get(f).map(|x| x.solid).filter(|b| cad.out.bodies.get(*b).is_some_and(|x| !x.surface)) {
                        if !crate::platform::WEB {
                            ui.separator();
                        }
                        // What is selected, when it is one of them.
                        let picked = selected_solids(cad);
                        chose_sub = post_process_menu(ui, cad, if picked.contains(&b) { &picked } else { std::slice::from_ref(&b) });
                    }
                }
                Some(Sel::Edge(e)) => {
                    measure_item(cad, Sel::Edge(e), &mut |t| item(ui, t));
                    if item(ui, "Fillet") {
                        if !cad.selection.contains(&Sel::Edge(e)) {
                            cad.selection = vec![Sel::Edge(e)];
                        }
                        commands::start_command(cad, CadCmd::Fillet);
                    }
                    if item(ui, "Chamfer") {
                        if !cad.selection.contains(&Sel::Edge(e)) {
                            cad.selection = vec![Sel::Edge(e)];
                        }
                        commands::start_command(cad, CadCmd::Chamfer);
                    }
                    ui.separator();
                    if item(ui, "Select Loop") {
                        let under = crate::view::pick_face(cad, vi, at).map(|x| x.0);
                        let l = crate::select::select_loop(&cad.out, e, under, &crate::select::chosen_edges(cad));
                        crate::select::add_edges(cad, &l);
                    }
                    if item(ui, "Select Tangency") {
                        let t = crate::select::select_tangency(&cad.out, e);
                        crate::select::add_edges(cad, &t);
                    }
                }
                Some(Sel::Plane(p)) => {
                    if item(ui, "Sketch") {
                        commands::start_sketch(cad, PlaneRef::Std(p), AfterSketch::None);
                    }
                    if item(ui, "Normal To") {
                        cad.view_requests.push(ViewRequest::NormalToggle(p.frame()));
                    }
                }
                Some(Sel::Feature(id)) if can_hide(cad, id) => {
                    let free = cad.pm.is_none() && cad.sketch.is_none();
                    let kind = cad.doc.get(id).map(|f| (f.kind.is_plane(), matches!(f.kind, FeatureKind::Sketch { .. })));
                    let (is_plane, is_sketch) = kind.unwrap_or((false, false));
                    ui.label(egui::RichText::new(cad.feature_name(id)).weak());
                    if is_plane && free && item(ui, "Sketch") {
                        commands::start_sketch(cad, PlaneRef::Feature(id), AfterSketch::None);
                    }
                    if let Some(fr) = cad.out.frames.get(&id).copied() {
                        if item(ui, "Normal To") {
                            cad.view_requests.push(ViewRequest::NormalToggle(fr));
                        }
                    }
                    if free && is_sketch && item(ui, "Edit Sketch") {
                        commands::edit_sketch(cad, id);
                    }
                    if free && is_sketch && item(ui, "Edit Sketch Plane") {
                        commands::start_replane(cad, id);
                    }
                    if free && is_sketch && item(ui, "Save as Weldment Profile...") {
                        crate::weld_profiles::open(cad, Some(id));
                    }
                    if free && !is_sketch && item(ui, "Edit Feature") {
                        commands::edit_feature(cad, id);
                    }
                    if item(ui, "Hide") {
                        show_hide(cad, id);
                    }
                }
                _ => {}
            }
            let place = crate::view::pick_face(cad, vi, at).map(|(_, t)| {
                let (o, d) = vi.ray(at);
                (o + d * t).as_dvec3()
            });
            if matches!(hit, Some(Sel::Face(_))) && !cad.in_assembly() && cad.sketch.is_none() && cad.pm.is_none() {
                ui.separator();
            }
            crate::looks_ui::menu(cad, &mut |t| item(ui, t), hit, place);
            // Body under the cursor
            let body = match hit {
                Some(Sel::Face(f)) => cad.out.faces.get(f).map(|x| x.solid),
                Some(Sel::Edge(e)) => cad.out.edges.get(e).map(|x| x.solid).filter(|s| *s != usize::MAX),
                _ => None,
            };
            let hidden = cad.hidden.clone();
            let was = |i: usize| hidden.get(i).copied().unwrap_or(false);
            if let Some(b) = body {
                ui.separator();
                ui.label(egui::RichText::new(cad.body_name(b)).weak());
                if item(ui, "Hide") {
                    cad.set_hidden(|i| was(i) || i == b);
                }
                if cad.pm.is_none() && cad.sketch.is_none() && cad.out.bodies.get(b).is_some_and(|x| !x.surface) && item(ui, "Move/Copy Body...") {
                    cad.selection = vec![Sel::Body(b)];
                    commands::start_command(cad, CadCmd::CopyBody);
                }
                if cad.pm.is_none() && cad.sketch.is_none() && !cad.in_assembly() && item(ui, "Delete/Keep Body...") {
                    delete_bodies(cad, &[b]);
                }
                if cad.out.bodies.get(b).is_some_and(|x| !x.surface) && item(ui, "Save Body as Part...") {
                    crate::bodies::start(cad, Some(vec![b]));
                }
                if !cad.in_assembly() && cad.out.bodies.get(b).is_some_and(|x| !x.surface) {
                    let picked = selected_solids(cad);
                    chose_sub |= export_bodies_menu(ui, cad, if picked.contains(&b) { &picked } else { std::slice::from_ref(&b) });
                }
                if item(ui, "Isolate") {
                    cad.isolate(&[b]);
                }
            }
            if cad.is_isolated() && item(ui, "Exit Isolate") {
                cad.exit_isolate();
            }
            if hidden.contains(&true) && item(ui, "Show All Bodies") {
                cad.set_hidden(|_| false);
            }
            if cad.sketch.is_some() {
                if item(ui, "Select") {
                    set_tool(cad, SketchTool::Select);
                }
                if item(ui, "Exit Sketch") {
                    commands::exit_sketch(cad, true);
                }
            }
            if cad.pm.is_some() {
                if item(ui, "OK") {
                    commands::ok_pm(cad);
                }
                if item(ui, "Cancel") {
                    commands::cancel_pm(cad);
                }
            }
            ui.separator();
            if item(ui, "Zoom to Fit") {
                cad.view_requests.push(ViewRequest::Fit);
            }
            if item(ui, "View Orientation...") {
                cad.orientation_popup = true;
            }
        });
    });
    // A press in its submenu (another popup) is not outside.
    let in_submenu = |p: egui::Pos2| ctx.layer_id_at(p).is_some_and(|l| l != resp.response.layer_id && l.order == egui::Order::Foreground);
    let clicked_outside = ctx.input(|i| i.pointer.primary_pressed()) && ctx.pointer_latest_pos().is_some_and(|p| !resp.response.rect.contains(p) && !in_submenu(p));
    if close || chose_sub || clicked_outside {
        cad.context_menu = None;
    }
}

/// A name being typed in a tree: focused and all selected at first, so that
/// typing replaces it. Some(true): take it (Enter, or a click elsewhere);
/// Some(false): keep the old one (Escape); None: still typing.
pub fn rename_field(ui: &egui::Ui, resp: &egui::Response, text: &str, what: u64) -> Option<bool> {
    let id = egui::Id::new("rename_field_started");
    let started = ui.data(|d| d.get_temp::<egui::Id>(id)) == Some(resp.id.with(what));
    if !started {
        ui.data_mut(|d| d.insert_temp(id, resp.id.with(what)));
        resp.request_focus();
        let mut st = egui::TextEdit::load_state(ui.ctx(), resp.id).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
        egui::TextEdit::store_state(ui.ctx(), resp.id, st);
        return None;
    }
    let (enter, escape) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
    let done = if escape {
        Some(false)
    } else if enter || resp.lost_focus() || !resp.has_focus() {
        Some(true)
    } else {
        None
    };
    if done.is_some() {
        ui.data_mut(|d| d.remove::<egui::Id>(id));
    }
    done
}

/// A bar for work whose end is not known: a piece of it goes to and fro.
pub fn busy_bar(ui: &mut egui::Ui, width: f32, height: f32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, height / 2.0, Color32::from_rgb(222, 226, 232));
    let t = ui.input(|i| i.time) as f32;
    let piece = r.width() * 0.3;
    // Smooth to and fro, once every two seconds.
    let x = (1.0 - (t * std::f32::consts::PI).cos()) / 2.0 * (r.width() - piece);
    p.rect_filled(egui::Rect::from_min_size(egui::pos2(r.left() + x, r.top()), egui::vec2(piece, height)), height / 2.0, ACCENT);
    ui.ctx().request_repaint();
}

/// "45 s", "2 min 5 s".
pub fn duration(s: u64) -> String {
    if s < 60 { format!("{s} s") } else { format!("{} min {} s", s / 60, s % 60) }
}

/// While a long build goes on: how far it is, and a way to give up opening.
fn loading_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(l) = cad.loading.clone() else { return };
    let mut cancel = false;
    // A feature of a part that takes long: (its id, skip it).
    let mut interrupt = None;
    crate::prompt::modal(ctx, "loading", &format!("{}…", l.title), 380.0, |ui| {
        let part = if l.total == 0 { 0.0 } else { l.done as f32 / l.total as f32 };
        if l.total == 0 {
            // Without steps to count (a file being read): a piece that goes to and fro.
            busy_bar(ui, 348.0, 10.0);
        } else {
            ui.add(egui::ProgressBar::new(part).desired_width(348.0).desired_height(10.0).fill(ACCENT));
        }
        ui.add_space(4.0);
        ui.add(egui::Label::new(egui::RichText::new(&l.step).size(12.0)).truncate());
        if !l.detail.is_empty() {
            ui.add(egui::Label::new(egui::RichText::new(&l.detail).size(11.5).color(egui::Color32::from_gray(110))).truncate());
        }
        // A step that takes long: it is still working, not stuck.
        if let Some(s) = l.taking() {
            ui.add(egui::Label::new(egui::RichText::new(format!("Still working on it… {}", duration(s))).size(11.5).color(egui::Color32::from_gray(110))));
        }
        let slow = l.feature.filter(|_| l.taking().is_some());
        if l.opening || l.watch.is_some() || slow.is_some() {
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if l.opening || l.watch.is_some() {
                    let stopping = l.watch.as_ref().is_some_and(|w| w.stopped());
                    ui.add_enabled_ui(!stopping, |ui| cancel = crate::prompt::button(ui, if stopping { "Stopping…" } else { "Cancel" }, false));
                }
                if let Some(id) = slow {
                    if crate::prompt::button(ui, "Stop Here", false) {
                        interrupt = Some((id, false));
                    }
                    if crate::prompt::button(ui, "Skip Feature", false) {
                        interrupt = Some((id, true));
                    }
                }
            });
        }
    });
    if let Some((id, skip)) = interrupt {
        commands::interrupt_build(cad, id, skip);
        return;
    }
    if let (true, Some(w)) = (cancel, &l.watch) {
        // It stops at its next step, and tells.
        w.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if !l.opening {
            return;
        }
    }
    if cancel {
        // Opening is given up: back to the document before, or the start page.
        if !crate::tabs::close_front(cad) {
            commands::reset_doc(cad);
            cad.home = true;
        }
        cad.set_status("Opening was cancelled.");
    }
}
