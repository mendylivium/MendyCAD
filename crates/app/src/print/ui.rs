//! The workspace's panels, in the app's own frame: the CommandManager's
//! "3D Printing" tab, the presets and settings where the PropertyManager
//! goes, and over the plate the preview's legend and sliders.

use bevy::math::Vec2;
use bevy_egui::egui::{self, Color32, Pos2, Rect, RichText, Stroke, pos2, vec2};
use mendy_document::print as doc;
use mendy_document::print::gcode::Feature;
use mendy_document::print::presets::{Kind, Origin, number_of};
use mendy_document::print::settings::{self, Setting, Tab, Ui as Widget};
use mendy_document::{DQuat, DVec3};

use super::slicer::{self, Found};
use super::{After, ColorBy, Drag, PrintWs, Stage};
use crate::icons::{Badge, Icon, icon_button};
use crate::state::Cad;

const SIDE: Color32 = Color32::from_rgb(250, 250, 251);
const LINE: Color32 = Color32::from_rgb(205, 208, 214);
const ACCENT: Color32 = Color32::from_rgb(0, 102, 204);
const CHANGED: Color32 = Color32::from_rgb(214, 110, 0);
const WARN: Color32 = Color32::from_rgb(200, 40, 30);

#[derive(Clone, Debug, PartialEq)]
enum Act {
    None,
    Slice,
    ExportGcode,
    Export3mf,
    SendWindow,
    Options,
}

/// Text for a number, without needless zeros.
fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// The panel at the left and what goes over the plate. Gives the rect of the
/// 3D view, and whether the arrow keys are taken (by the preview's sliders).
pub fn workspace(root: &mut egui::Ui, cad: &mut Cad, vi: &crate::view::ViewInfo) -> (Rect, bool) {
    let ctx = root.ctx().clone();
    // A command of the model (from the menus) goes back to the model; in
    // the 3D Printing tab there is no model for it.
    if cad.pm.is_some() || cad.sketch.is_some() {
        if cad.print_tab {
            cad.pm = None;
            if cad.sketch.is_some() {
                crate::commands::exit_sketch(cad, false);
            }
            cad.set_status("That is for a part: open its tab.");
        } else {
            super::leave(cad);
            return (root.available_rect_before_wrap(), false);
        }
    }
    let Some(mut ws) = cad.print.take() else { return (root.available_rect_before_wrap(), false) };
    ws.fix_pitch();
    // Zoom to Fit (and coming to this tab): the bed worked on.
    if cad.view_requests.iter().any(|r| matches!(r, crate::commands::ViewRequest::Fit)) {
        cad.view_requests.retain(|r| !matches!(r, crate::commands::ViewRequest::Fit));
        ws.fit = true;
    }
    poll(&mut ws, cad);
    let leave = crate::side::shown(cad, false) && side_panel(root, &mut ws, cad);
    let vp = root.available_rect_before_wrap();
    if ws.fit && vp.width() > 10.0 {
        ws.fit = false;
        let (t, r, s) = super::bed_view(&ws, Vec2::new(vp.width(), vp.height()));
        cad.view_requests.push(crate::commands::ViewRequest::Saved(t, r, s));
    }
    let mut keys = false;
    let mut act = Act::None;
    match ws.stage {
        Stage::Prepare => {
            if ws.lay_face {
                draw_stand(&ctx, vp, &mut ws, vi);
            }
            mouse(&ctx, vp, &mut ws, cad, vi);
            item_menu(&ctx, &mut ws);
            prepare_keys(&ctx, &mut ws);
        }
        Stage::Preview => {
            if ws.sliced.is_some() {
                legend(&ctx, vp, &mut ws);
                nozzle_label(&ctx, vp, &ws, vi);
                layer_slider(&ctx, vp, &mut ws);
                move_slider(&ctx, vp, &mut ws);
                keys = preview_keys(&ctx, &mut ws);
            } else {
                egui::Area::new("print_unsliced".into()).fixed_pos(vp.center() - vec2(150.0, 20.0)).order(egui::Order::Background).show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Not sliced yet.");
                            if icon_button(ui, Icon::Slice, 22.0, Some("Slice Plate"), false, ws.job.is_none(), "Turns the plate into G-code with OrcaSlicer.").clicked() {
                                act = Act::Slice;
                            }
                        });
                    });
                });
            }
        }
    }
    heads_up(&ctx, vp, &mut ws, cad);
    crate::side::handle(&ctx, vp, cad);
    bed_labels(&ctx, vp, &ws, vi);
    editor(&ctx, vp, &mut ws, cad);
    poll_reading(&mut ws, cad);
    manager_window(&ctx, &mut ws, cad);
    device_window(&ctx, &mut ws, cad);
    missing(&ctx, &mut ws);
    progress(&ctx, &mut ws);
    if act == Act::Slice {
        slice(&mut ws, cad, After::Nothing);
    }
    let tab = ws.is_tab();
    cad.print = Some(ws);
    super::keep_in_document(cad);
    if leave && !tab {
        super::leave(cad);
    }
    if tab {
        tab_keys(&ctx, cad);
    }
    (vp, keys)
}

/// The document keys in the 3D Printing tab (the model's are not
/// listened to while printing).
fn tab_keys(ctx: &egui::Context, cad: &mut Cad) {
    if ctx.egui_wants_keyboard_input() || cad.prompt.is_some() || cad.notice.is_some() {
        return;
    }
    let (c, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
    if !c {
        return;
    }
    let key = |k: egui::Key| ctx.input(|i| i.key_pressed(k));
    if key(egui::Key::S) {
        crate::commands::save_doc(cad, shift);
    } else if key(egui::Key::W) {
        crate::commands::close_doc(cad);
    } else if key(egui::Key::O) {
        crate::commands::open_doc(cad);
    } else if key(egui::Key::N) {
        crate::commands::new_doc(cad);
    }
}

/// "Bed 1", "Bed 2"… at the front left corner of each, when there are several.
fn bed_labels(ctx: &egui::Context, vp: Rect, ws: &PrintWs, vi: &crate::view::ViewInfo) {
    let n = ws.plate.bed_count();
    if n < 2 {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("print_bed_labels"))).with_clip_rect(vp);
    for k in 0..n {
        let at = vi.to_screen_d(DVec3::new(ws.bed_x(k), 0.0, 6.0));
        let on = k == ws.active();
        let c = if on { Color32::from_rgb(60, 140, 255) } else { Color32::from_rgb(150, 156, 166) };
        painter.text(pos2(at.x, at.y), egui::Align2::LEFT_TOP, format!("Bed {}", k + 1), egui::FontId::proportional(if on { 15.0 } else { 13.0 }), c);
    }
}

/// The CommandManager while printing: one tab, "3D Printing", whose buttons
/// look and work as the Features tab's do.
pub fn ribbon(root: &mut egui::Ui, cad: &mut Cad) {
    let Some(mut ws) = cad.print.take() else { return };
    let mut act = Act::None;
    crate::ui::command_manager_one(root, "3D Printing", |ui| buttons(ui, &mut ws, &mut act));
    match act {
        Act::Slice => slice(&mut ws, cad, After::Nothing),
        Act::ExportGcode => export_gcode(&mut ws, cad),
        Act::Export3mf => export_3mf(&mut ws, cad),
        Act::SendWindow => ws.send = if ws.send.is_some() { None } else { Some(super::send::SendUi::new()) },
        _ => {}
    }
    cad.print = Some(ws);
    match act {
        Act::Options => crate::prefs_ui::open(cad, crate::prefs_ui::Page::Printing),
        _ => {}
    }
}

fn buttons(ui: &mut egui::Ui, ws: &mut PrintWs, act: &mut Act) {
    let big = 30.0;
    let free = ws.job.is_none();
    let any = !ws.selected.is_empty();
    let parts = !ws.plate.items.is_empty();
    let ids = ws.selected.clone();
    let b = |ui: &mut egui::Ui, icon: Icon, label: &str, on: bool, enabled: bool, tip: &str| icon_button(ui, icon, big, Some(label), on, enabled, tip).clicked();
    if b(ui, Icon::Prepare, "Prepare", ws.stage == Stage::Prepare, true, "Places the parts on the printer's bed.") {
        ws.stage = Stage::Prepare;
    }
    if b(ui, Icon::PrintPreview, "Preview", ws.stage == Stage::Preview, true, "Shows the toolpaths of the sliced plate, layer by layer.") {
        // As OrcaSlicer: a plate changed since it was sliced is sliced
        // again (and not while a part is off the bed), never shown old.
        if ws.stage != Stage::Preview && free && parts && (ws.sliced.is_none() || ws.stale()) {
            *act = Act::Slice;
        } else {
            ws.stage = Stage::Preview;
        }
    }
    ui.separator();
    if b(ui, Icon::Slice, "Slice\nPlate", false, free && parts, "Turns the bed worked on into G-code with OrcaSlicer.") {
        *act = Act::Slice;
    }
    if b(ui, Icon::Gcode, "Export\nG-code", false, free && parts, "Saves the G-code for the printer (its SD card, or to send to it).") {
        *act = Act::ExportGcode;
    }
    if b(ui, Icon::Save, "Export\n3MF Project", false, free && parts, "Saves the plate with its settings, to open in OrcaSlicer.") {
        *act = Act::Export3mf;
    }
    if b(ui, Icon::Badged(&Icon::Printer, Badge::Send), "Printer\nManager", ws.send.is_some(), true, "The printers saved, each with its profile: add or change them, choose the one printed on, and send the sliced plate to it (Bambu Lab in LAN Only mode, Klipper or OctoPrint).") {
        *act = Act::SendWindow;
    }
    ui.separator();
    // Beds: another one, or the one worked on taken away.
    if ws.is_tab() {
        if b(ui, Icon::Badged(&Icon::Printer, Badge::Plus), "Add\nBed", false, true, "Another bed beside the others, to put more parts on. Click a bed to work on it.") {
            ws.add_bed();
            ws.stage = Stage::Prepare;
        }
        let n = ws.plate.bed_count();
        let k = ws.active();
        if b(ui, Icon::Badged(&Icon::Printer, Badge::Minus), "Delete\nBed", false, n > 1, &format!("Takes bed {} away, with what is on it.", k + 1)) {
            ws.delete_bed(k);
            ws.stage = Stage::Prepare;
        }
        ui.separator();
    }
    // The parts of the model not on the plate yet (in the tab, parts come
    // from their own tabs: Post Process ▸ 3D Printing).
    let off: Vec<(mendy_document::print::Source, String)> = ws.sources.iter().filter(|s| !ws.plate.items.iter().any(|i| i.source == s.0)).cloned().collect();
    let r = icon_button(ui, Icon::AddPart, big, Some("Add\nPart"), false, !ws.is_tab(), "Puts another part of the model on the plate.");
    egui::Popup::menu(&r).show(|ui| {
        if off.is_empty() {
            ui.label(RichText::new("All are on the plate; use Copy for more.").weak());
        }
        for (s, n) in &off {
            if crate::icons::menu_row(ui, Some(Icon::Part), true, n).clicked() {
                ws.keep();
                ws.add(std::slice::from_ref(s));
                ws.stage = Stage::Prepare;
                ui.close();
            }
        }
    });
    if b(ui, Icon::Arrange, "Arrange", false, parts, "Places the parts of the bed worked on side by side in its middle.") {
        ws.keep();
        ws.arrange(None);
        ws.stage = Stage::Prepare;
    }
    if b(ui, Icon::Center, "Center", false, any, "Moves the selected parts to the middle of the bed.") {
        ws.keep();
        ws.center(&ids);
    }
    if b(ui, Icon::Orient, "Auto\nOrient", false, any, "Turns the selected parts onto the flat side they stand on best.") {
        ws.keep();
        for id in &ids {
            ws.orient(*id);
        }
    }
    if b(ui, Icon::LayFlat, "Lay on\nFace", ws.lay_face, any, "Click a face of a part: the part turns so that the face lies on the bed.") {
        ws.lay_face = !ws.lay_face;
        ws.stage = Stage::Prepare;
    }
    if b(ui, Icon::CopyBody, "Copy", false, any, "Adds copies of the selected parts to the plate.") {
        ws.keep();
        ws.copy(&ids);
    }
    if b(ui, Icon::DeleteBody, "Remove", false, any, "Takes the selected parts off the plate (Delete). The model keeps them.") {
        ws.keep();
        ws.delete(&ids);
    }
    ui.separator();
    for (kind, icon, label) in [(Kind::Machine, kind_icon(Kind::Machine), "Printer\nSettings"), (Kind::Filament, kind_icon(Kind::Filament), "Filament\nSettings"), (Kind::Process, kind_icon(Kind::Process), "Process\nSettings")] {
        if b(ui, icon, label, ws.editor == Some(kind), true, &format!("All the {} settings: change them, and save them as a preset of your own.", kind.title().to_lowercase())) {
            open_editor(ws, kind);
        }
    }
    if b(ui, Icon::Badged(&Icon::Slice, Badge::Cog), "Slicer\nOptions", false, true, "Where OrcaSlicer is, and the presets.") {
        *act = Act::Options;
    }
}

fn open_editor(ws: &mut PrintWs, kind: Kind) {
    ws.editor = Some(kind);
    ws.save_name = ws.preset(kind).map(|p| p.name.clone()).unwrap_or_default();
    if kind == Kind::Process && !Tab::PROCESS.contains(&ws.tab) {
        ws.tab = Tab::Quality;
    }
}

/// The view's little toolbar at the top of the plate, as over the model.
fn heads_up(ctx: &egui::Context, vp: Rect, ws: &mut PrintWs, cad: &mut Cad) {
    if vp.width() < 250.0 {
        return;
    }
    egui::Area::new("headsup".into()).fixed_pos(pos2(vp.center().x - 60.0, vp.top() + 6.0)).order(egui::Order::Background).show(ctx, |ui| {
        egui::Frame::new().fill(Color32::from_rgba_unmultiplied(250, 250, 252, 225)).corner_radius(4).stroke(Stroke::new(1.0, Color32::from_rgb(200, 204, 210))).inner_margin(egui::Margin::symmetric(4, 2)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if icon_button(ui, Icon::Fit, 20.0, None, false, true, "Zoom to Fit: the whole bed (F)").clicked() {
                    ws.fit = true;
                }
                if icon_button(ui, Icon::PrevView, 20.0, None, false, true, "Previous View").clicked() {
                    cad.view_requests.push(crate::commands::ViewRequest::Previous);
                }
                ui.separator();
                if icon_button(ui, Icon::ViewCube, 20.0, None, cad.orientation_popup, true, "View Orientation (Space)").clicked() {
                    cad.orientation_popup = !cad.orientation_popup;
                }
                let r = icon_button(ui, Icon::Display, 20.0, None, false, true, "Display Style");
                egui::Popup::menu(&r).show(|ui| {
                    // The model's: what is chosen here is chosen there.
                    crate::icons::display_styles(ui, &mut cad.display);
                    ui.separator();
                    // The plate's own: on at first, as slicers show it.
                    crate::icons::menu_check(ui, &mut ws.perspective, Icon::Perspective, "Perspective");
                });
            });
        });
    });
}

/// The status bar's words while printing (None: not printing).
pub fn hint(cad: &Cad) -> Option<String> {
    let ws = cad.print.as_ref().filter(|w| w.open)?;
    Some(
        match ws.stage {
            Stage::Prepare if ws.lay_face => "Click the face to lay on the bed.",
            Stage::Prepare => "Click a part to select it, drag it to move it; right-click for more.",
            Stage::Preview => "Up/Down: layers; Left/Right: the moves of the top layer.",
        }
        .into(),
    )
}

/// The right of the status bar while printing: which OrcaSlicer is used.
pub fn status_right(ui: &mut egui::Ui, cad: &mut Cad) {
    match slicer::found() {
        Found::Yes(s) => {
            ui.label(RichText::new(format!("{} ({})", s.version, s.how)).size(12.0)).on_hover_text(s.program.display().to_string());
        }
        Found::Looking => {
            ui.label(RichText::new("Looking for OrcaSlicer...").size(12.0));
        }
        Found::No => {
            if ui.link(RichText::new("OrcaSlicer not found - set up").size(12.0).color(WARN)).clicked() {
                if let Some(w) = cad.print.as_mut() {
                    w.missing = true;
                }
            }
        }
    }
    ui.separator();
    let words = if cad.print_tab { format!("Bed {} of {}", cad.print.as_ref().map_or(1, |w| w.active() + 1), cad.print.as_ref().map_or(1, |w| w.plate.bed_count())) } else { format!("3D Printing {}", name_of(cad)) };
    ui.label(RichText::new(words).size(12.0));
}

/// What the slicing thread made, once it is done.
fn poll(ws: &mut PrintWs, cad: &mut Cad) {
    let Some(r) = ws.job.as_ref().and_then(|j| j.done()) else { return };
    let took = ws.job.as_ref().map_or(0.0, |j| j.since.elapsed().as_secs_f64());
    ws.job = None;
    match r {
        Ok(s) => {
            if let Some(p) = &s.project {
                cad.status = format!("Saved {}.", p.display());
            }
            if s.gcode.is_some() {
                let stats = s.stats.clone().unwrap_or_default();
                cad.status = format!("Sliced in {took:.1} s: {}, {:.1} g of filament.", stats.time_text(), stats.grams);
                let gcode = s.gcode.clone();
                ws.take(s);
                match (std::mem::replace(&mut ws.after, After::Nothing), gcode) {
                    (After::SaveGcode(to), Some(from)) => save_gcode(&from, &to, cad),
                    (After::Send(i), Some(_)) => send_now(ws, cad, i),
                    _ => {}
                }
            }
        }
        Err(e) if e == slicer::CANCELLED => {
            ws.after = After::Nothing;
            cad.status = "Slicing was cancelled.".into();
        }
        Err(e) => {
            ws.after = After::Nothing;
            cad.notice = Some(crate::import_ui::Notice { title: "The plate could not be sliced".into(), text: e, convert: None });
        }
    }
}

fn save_gcode(from: &std::path::Path, to: &std::path::Path, cad: &mut Cad) {
    match std::fs::copy(from, to) {
        Ok(_) => cad.status = format!("Saved {}.", to.display()),
        Err(e) => cad.notice = Some(crate::import_ui::Notice { title: "G-code".into(), text: format!("Cannot save {}: {e}", to.display()), convert: None }),
    }
}

fn name_of(cad: &Cad) -> String {
    if cad.in_assembly() { cad.asm.as_ref().map(|a| a.a.name.clone()).unwrap_or_default() } else { cad.doc.name.clone() }
}

/// Starts slicing, or says why it cannot.
fn slice(ws: &mut PrintWs, cad: &mut Cad, after: After) {
    if ws.job.is_some() {
        return;
    }
    if ws.printed().next().is_none() {
        cad.status = if ws.plate.bed_count() > 1 { format!("There is nothing on bed {}.", ws.active() + 1) } else { "There is nothing on the plate.".into() };
        return;
    }
    if let Some(i) = ws.printed().find(|i| ws.off_bed(i)) {
        cad.notice = Some(crate::import_ui::Notice { title: "Off the bed".into(), text: format!("{} is not all on the bed (it is red). Move it, turn it, make it smaller, or click Arrange.", i.name), convert: None });
        return;
    }
    match slicer::found() {
        Found::Yes(s) => {
            ws.after = after;
            let input = ws.input(true, None);
            ws.job = Some(slicer::start(s, input));
        }
        Found::No => ws.missing = true,
        Found::Looking => cad.status = "Still looking for OrcaSlicer; try again in a moment.".into(),
    }
}

/// Sends the sliced plate to the printer saved at `i`, slicing it first
/// when what was sliced is not what is on the plate.
fn send_now(ws: &mut PrintWs, cad: &mut Cad, i: usize) {
    use super::send;
    let stale = ws.stale();
    let w = ws.send.get_or_insert_with(send::SendUi::new);
    let Some(c) = w.saved.printers.get(i).cloned() else { return };
    if let Some(m) = c.missing() {
        w.said = Some(Err(format!("Enter {m} of {} (Edit).", c.name)));
        return;
    }
    let fresh = ws.sliced.as_ref().filter(|_| !stale).and_then(|s| if c.kind.wants_3mf() { s.gcode_3mf.clone() } else { s.gcode.clone() });
    match fresh {
        Some(file) => {
            let mapping = ws.ams_mapping();
            let w = ws.send.get_or_insert_with(send::SendUi::new);
            w.said = None;
            w.job = Some(send::start(c.clone(), file, send::file_name(&name_of(cad), c.kind), w.saved.options, mapping));
            cad.status = format!("Sending to {}...", c.name);
        }
        None => slice(ws, cad, After::Send(i)),
    }
}

/// The printer profile in use: the machine preset's name.
fn profile_now(ws: &PrintWs) -> String {
    ws.preset(Kind::Machine).map(|p| p.name.clone()).unwrap_or_default()
}

/// The Printer Manager shows the printers as they are saved.
fn sync_manager(ws: &mut PrintWs) {
    if let Some(w) = ws.send.as_mut() {
        let s = super::send::saved();
        (w.saved.printers, w.saved.last) = (s.printers, s.last);
    }
}

/// Chooses the printer saved at `k`: the one sent to and watched, with its
/// profile. One saved without a profile takes the one in use.
fn use_printer(ws: &mut PrintWs, cad: &mut Cad, k: usize) {
    use super::send;
    if send::saved().last != k {
        // What was read is another printer's.
        ws.trays.clear();
    }
    send::choose(k);
    let Some(c) = send::saved().printers.get(k).cloned() else { return };
    let now = profile_now(ws);
    if c.profile.is_empty() {
        if !now.is_empty() {
            send::keep_printer(Some(k), send::Connection { profile: now, ..c });
        }
    } else if c.profile != now {
        if ws.lib.of(Kind::Machine).any(|p| p.name == c.profile) {
            choose(ws, Kind::Machine, &c.profile);
        } else {
            cad.status = format!("The profile of {} ({}) is not among the presets here; {now} is kept.", c.name, c.profile);
        }
    }
    sync_manager(ws);
}

/// How a saved printer is listed: its name and profile.
fn printer_text(c: &super::send::Connection) -> String {
    if c.profile.is_empty() { c.name.clone() } else { format!("{}  ·  {}", c.name, c.profile) }
}

/// Printer and Profile, at the top of the panel: one of the printers of the
/// Printer Manager (its profile comes with it), and the profile's settings.
/// With no printer saved yet, the profile is chosen here.
fn printer_rows(ui: &mut egui::Ui, ws: &mut PrintWs, cad: &mut Cad) {
    use super::send;
    let s = send::saved();
    let (mut chosen, mut add, mut manager, mut edit) = (None, false, false, false);
    let editing = ws.editor == Some(Kind::Machine);
    let dark = Color32::from_rgb(30, 32, 36);
    let tip = "The printer printed on: the plate is sliced for its profile and sent to it. The printers are added and changed in the Printer Manager.";
    field_row(ui, RichText::new("Printer").color(dark), Some(Icon::Printer), tip, |ui| {
        field_box(ui, |ui| {
            if s.printers.is_empty() {
                let r = ui.add_sized([ui.available_width(), ROW], egui::Button::new(RichText::new("+  Add Printer").size(12.0)));
                add = r.on_hover_text("A printer and its profile; on the network (Bambu Lab in LAN Only mode, Klipper or OctoPrint) to send to it, or not.").clicked();
                return;
            }
            let now = s.printers.get(s.last).map(|c| c.name.clone()).unwrap_or_default();
            egui::ComboBox::from_id_salt("print_printer").width(ui.available_width()).truncate().selected_text(now).show_ui(ui, |ui| {
                for (k, c) in s.printers.iter().enumerate() {
                    if ui.selectable_label(k == s.last, printer_text(c)).clicked() {
                        chosen = Some(k);
                    }
                }
                ui.separator();
                if ui.button("+  Add Printer").clicked() {
                    add = true;
                }
            }).response.on_hover_text(s.printers.get(s.last).map(|c| format!("{}\n{}{}", printer_text(c), c.kind.name(), if c.host.trim().is_empty() { String::new() } else { format!(", {}", c.host.trim()) })).unwrap_or_default());
        });
        action_cell(ui, |ui| {
            manager = icon_button(ui, Icon::Badged(&Icon::Printer, Badge::Cog), 18.0, None, ws.send.is_some(), true, "Printer Manager: the printers saved, adding and changing them, and sending to one").clicked();
        });
    });
    let now = profile_now(ws);
    let changed = ws.plate.changes.keys().any(|k| settings::find(k).is_some_and(|s| s.kind == Kind::Machine));
    let theirs = s.printers.get(s.last).map(|c| c.profile.clone()).filter(|p| !p.is_empty() && *p != now);
    field_row(ui, RichText::new("Profile").color(dark), Some(Icon::PrintSettings), "The printer's profile (OrcaSlicer's machine preset): its bed, nozzle and G-code.", |ui| {
        field_box(ui, |ui| {
            if s.printers.is_empty() {
                preset_combo(ui, ws, Kind::Machine, 0, ui.available_width());
                return;
            }
            let text = if changed { format!("{now} *") } else { now.clone() };
            let colour = if theirs.is_some() { CHANGED } else { Color32::from_rgb(70, 76, 88) };
            let r = ui.add(egui::Label::new(RichText::new(text).size(12.0).color(colour)).truncate());
            match &theirs {
                Some(p) => r.on_hover_text(format!("Not the profile of this printer ({p}): choose the printer again to use it, or change it in the Printer Manager.")),
                None => r.on_hover_text("Its settings are changed with the button at the right; another profile is chosen in the Printer Manager."),
            };
        });
        action_cell(ui, |ui| {
            edit = icon_button(ui, Icon::Options, 18.0, None, editing, true, "Printer settings: change them, save them as a preset of your own").clicked();
        });
    });
    if edit {
        open_editor(ws, Kind::Machine);
    }
    if let Some(k) = chosen {
        use_printer(ws, cad, k);
    }
    if add && ws.device.is_none() {
        ws.device = Some(send::DeviceUi::new_printer(&profile_now(ws)));
    }
    if manager {
        ws.send = if ws.send.is_some() { None } else { Some(send::SendUi::new()) };
    }
    // The printer chosen is watched, when it is on the network (again when
    // its settings change).
    let on = send::device().filter(|c| c.kind.networked());
    if ws.watch.as_ref().map(|w| &w.of) != on.as_ref() {
        ws.watch = on.map(send::watch);
    }
    // Sync from Printer on its own: what a Bambu Lab printer has loaded,
    // once it says and again when a spool changes.
    let loaded = ws.watch.as_ref().and_then(|w| w.trays().map(|t| (t, w.of.name.clone())));
    if let Some((t, from)) = loaded.filter(|(t, _)| !t.is_empty() && *t != ws.trays && ws.reading.is_none()) {
        apply_trays(ws, cad, &t, &from);
    }
    if let Some(w) = &ws.watch {
        if status_line(ui, w, false).clicked() && ws.send.is_none() {
            ws.send = Some(send::SendUi::new());
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    }
}

/// The Printer Manager: the printers saved (a table: choose, change or add
/// one), and sending the plate to the one chosen.
fn manager_window(ctx: &egui::Context, ws: &mut PrintWs, cad: &mut Cad) {
    use super::send;
    let Some(w) = ws.send.as_mut() else { return };
    if let Some(r) = w.job.as_ref().and_then(|j| j.done()) {
        w.job = None;
        cad.status = match &r {
            Ok(t) => t.clone(),
            Err(e) => e.lines().next().unwrap_or_default().to_string(),
        };
        w.said = Some(r);
    }
    let busy = w.job.is_some() || ws.job.is_some();
    let slicing_to_send = ws.job.is_some() && matches!(ws.after, After::Send(_));
    let sliced = ws.sliced.is_some();
    let editing = ws.device.is_some();
    let profile = profile_now(ws);
    let (mut open, mut go, mut close, mut add) = (true, false, false, false);
    let (mut pick, mut edit) = (None, None);
    let mapping = ws.ams_mapping();
    let watch = ws.watch.as_ref();
    let w = ws.send.as_mut().unwrap();
    egui::Window::new("Printer Manager").id(egui::Id::new("print_send")).open(&mut open).collapsible(false).resizable(false).default_pos(ctx.content_rect().center() - vec2(300.0, 220.0)).show(ctx, |ui| {
        ui.set_width(600.0);
        if w.saved.printers.is_empty() {
            ui.add(egui::Label::new("No printer yet. Add one with its profile: a Bambu Lab printer in LAN Only mode, a Klipper printer (Neptune 4, Ender-3 V3 KE) or one run by OctoPrint, to send to it; or one not on the network, for its profile alone.").wrap());
        } else {
            egui::Grid::new("print_printers").num_columns(6).striped(true).spacing([10.0, 4.0]).min_row_height(ROW + 2.0).show(ui, |ui| {
                for h in ["", "Name", "Profile", "Connection", "Address", ""] {
                    ui.label(RichText::new(h).strong().size(12.0));
                }
                ui.end_row();
                for (k, c) in w.saved.printers.iter().enumerate() {
                    let on = k == w.saved.last;
                    if ui.radio(on, "").on_hover_text("Print on this one").clicked() {
                        pick = Some(k);
                    }
                    // Cells of a width, their words at the left as the headings.
                    let cell = |ui: &mut egui::Ui, w: f32, add: &mut dyn FnMut(&mut egui::Ui) -> egui::Response| ui.allocate_ui_with_layout(vec2(w, ROW), egui::Layout::left_to_right(egui::Align::Center), |ui| add(ui)).inner;
                    if cell(ui, 130.0, &mut |ui| ui.add(egui::Button::selectable(on, RichText::new(&c.name).strong()).truncate())).clicked() {
                        pick = Some(k);
                    }
                    let p = if c.profile.is_empty() { "(the one in use)".to_string() } else { c.profile.clone() };
                    cell(ui, 190.0, &mut |ui| ui.add(egui::Label::new(RichText::new(&p).size(12.0)).truncate())).on_hover_text(&p);
                    ui.label(RichText::new(c.kind.name()).size(12.0));
                    ui.label(RichText::new(if c.host.trim().is_empty() { "—" } else { c.host.trim() }).size(12.0));
                    if icon_button(ui, Icon::Options, 18.0, None, false, !editing, "Change it: name, profile, connection").clicked() {
                        edit = Some(k);
                    }
                    ui.end_row();
                }
            });
        }
        ui.add_space(2.0);
        if ui.add_enabled(!editing, egui::Button::new("+  Add Printer").min_size(vec2(0.0, 26.0))).clicked() {
            add = true;
        }
        if let Some(c) = w.chosen().cloned() {
            ui.add_space(4.0);
            ui.separator();
            ui.label(RichText::new(format!("Send to {}", c.name)).strong());
            if let Some(wt) = watch.filter(|wt| wt.of == c) {
                status_line(ui, wt, false);
            }
            if !c.kind.networked() {
                ui.add(egui::Label::new(RichText::new("It is not on the network: save the G-code (Export G-code) and print it from a card or USB stick, or give it a connection (the button in its row).").weak().size(11.5)).wrap());
            } else {
                let o = &mut w.saved.options;
                ui.checkbox(&mut o.start, "Start printing").on_hover_text("Off: the file is only put on the printer.");
                if c.kind == send::Kind::Bambu {
                    ui.add_enabled_ui(o.start, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.checkbox(&mut o.bed_leveling, "Bed leveling");
                            ui.checkbox(&mut o.flow_cali, "Flow calibration");
                            ui.checkbox(&mut o.timelapse, "Timelapse");
                            ui.checkbox(&mut o.use_ams, "Use AMS").on_hover_text("Each filament from its AMS slot; off: the external spool.");
                        });
                    });
                    if o.use_ams {
                        let line = mapping.iter().enumerate().map(|(i, m)| format!("{} {}", i + 1, slot_short(*m))).collect::<Vec<_>>().join(",  ");
                        ui.label(RichText::new(format!("AMS: {line}")).size(11.5)).on_hover_text("The slot of each filament is chosen under Filament, in the panel (the tag beside its color).");
                        if mapping.iter().any(|m| *m >= 254) && mapping.iter().any(|m| *m < 254) {
                            ui.label(RichText::new("The external spool cannot be used with AMS slots in one print.").color(WARN).size(11.0));
                        }
                    }
                }
                if !c.profile.is_empty() && c.profile != profile {
                    ui.label(RichText::new(format!("The plate is sliced for {profile}, not {}.", c.profile)).color(CHANGED).size(11.5));
                }
            }
        }
        if let Some(j) = &w.job {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("{}: {}", j.what, j.told()));
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        } else if slicing_to_send {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Slicing first...");
            });
        }
        match &w.said {
            Some(Ok(t)) => {
                ui.add(egui::Label::new(RichText::new(t).color(ACCENT)).wrap());
            }
            Some(Err(e)) => {
                ui.add(egui::Label::new(RichText::new(e).color(WARN)).wrap());
            }
            None => {}
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::prompt::button(ui, "Close", false) {
                    close = true;
                }
                let can = w.chosen().is_some_and(|c| c.kind.networked());
                if can {
                    let label = if sliced { "Send" } else { "Slice and Send" };
                    ui.add_enabled_ui(!busy && !editing, |ui| {
                        if crate::prompt::button(ui, label, true) {
                            go = true;
                        }
                    });
                }
            });
        });
    });
    if let Some(k) = pick {
        use_printer(ws, cad, k);
    }
    if let Some(k) = edit {
        ws.device = send::DeviceUi::edit(k);
    }
    if add && ws.device.is_none() {
        ws.device = Some(send::DeviceUi::new_printer(&profile));
    }
    if go {
        if let Some(w) = ws.send.as_ref() {
            send::save(&w.saved);
            let i = w.saved.last;
            send_now(ws, cad, i);
        }
    }
    if !open || close {
        if let Some(w) = ws.send.as_ref() {
            send::save(&w.saved);
        }
        if ws.send.as_ref().is_none_or(|w| w.job.is_none()) {
            ws.send = None;
        }
    }
}

fn export_gcode(ws: &mut PrintWs, cad: &mut Cad) {
    let name = name_of(cad);
    if matches!(slicer::found(), Found::No) {
        ws.missing = true;
        return;
    }
    let Some(to) = crate::platform::save_path("G-code", "gcode", &name) else { return };
    let fresh = ws.sliced.as_ref().and_then(|s| s.gcode.clone()).filter(|_| !ws.stale());
    match fresh {
        Some(from) => save_gcode(&from, &to, cad),
        None => slice(ws, cad, After::SaveGcode(to)),
    }
}

/// The plate as a 3MF project: OrcaSlicer's (with the settings) when it is
/// here, else the parts alone.
fn export_3mf(ws: &mut PrintWs, cad: &mut Cad) {
    let name = name_of(cad);
    let Some(to) = crate::platform::save_path("3MF project", "3mf", &name) else { return };
    if let Found::Yes(s) = slicer::found() {
        if ws.job.is_none() {
            let input = ws.input(false, Some(to));
            ws.job = Some(slicer::start(s, input));
        }
        return;
    }
    let (_, origin) = ws.bed();
    let x0 = ws.bed_x(ws.active());
    let bodies: Vec<mendy_document::export::MeshBody> = ws
        .printed()
        .filter_map(|i| {
            let m = ws.mesh(i)?.placed(i);
            let points = m.points.iter().map(|p| mendy_document::print::to_bed(*p) + DVec3::new(origin[0] - x0, origin[1], 0.0)).collect();
            Some(mendy_document::export::MeshBody { name: i.name.clone(), points, triangles: m.triangles })
        })
        .collect();
    match crate::platform::write_atomic(&to, mendy_document::export::three_mf(&bodies)) {
        Ok(_) => cad.status = format!("Saved {} (the parts as they lie on the plate).", to.display()),
        Err(e) => cad.status = format!("Cannot save {}: {e}", to.display()),
    }
}

/// Where the PropertyManager goes (a width of its own, not the
/// FeatureManager's: its rows need more): the presets, the parts on the plate and
/// the settings, in its folding groups. True: OK or Cancel was clicked.
fn side_panel(root: &mut egui::Ui, ws: &mut PrintWs, cad: &mut Cad) -> bool {
    let mut leave = false;
    egui::Panel::left("print_panel").resizable(true).default_size(340.0).min_size(290.0).max_size(560.0).frame(egui::Frame::new().fill(SIDE).inner_margin(egui::Margin::same(0)).stroke(Stroke::new(1.0, LINE))).show(root, |ui| {
        if ws.is_tab() {
            crate::ui::pm_title(ui, "3D Printing", Icon::Printer);
        } else {
            let (ok, cancel) = crate::ui::pm_header(ui, "3D Printing", Icon::Printer);
            leave = ok || cancel;
        }
        egui::ScrollArea::vertical().id_salt("print_side_scroll").auto_shrink([false, false]).show(ui, |ui| {
            for kind in [Kind::Machine, Kind::Filament, Kind::Process] {
                let icon = match kind {
                    Kind::Machine => Icon::Printer,
                    Kind::Filament => Icon::Filament,
                    Kind::Process => Icon::PrintSettings,
                };
                crate::ui::group_icon(ui, kind.title(), Some(icon), |ui| {
                    if kind == Kind::Filament {
                        filaments(ui, ws);
                        return;
                    }
                    if kind == Kind::Machine {
                        printer_rows(ui, ws, cad);
                        if let Some(s) = settings::find("curr_bed_type") {
                            row(ui, ws, s, "printer", Some(Icon::Bed));
                        }
                        return;
                    }
                    let mut edit = false;
                    let editing = ws.editor == Some(kind);
                    split_row(
                        ui,
                        |ui| preset_combo(ui, ws, kind, 0, ui.available_width()),
                        |ui| edit = icon_button(ui, Icon::Options, 18.0, None, editing, true, &format!("{} settings: change them, save them as a preset of your own", kind.title())).clicked(),
                    );
                    if edit {
                        open_editor(ws, kind);
                    }
                });
            }
            crate::ui::group_icon(ui, "Parts on the Plate", Some(Icon::Part), |ui| objects(ui, ws, cad));
            crate::ui::group_icon(ui, "Settings", Some(Icon::Options), |ui| {
                from_right(ui, |ui| {
                    ui.checkbox(&mut ws.advanced, "Advanced");
                    ui.add(egui::TextEdit::singleline(&mut ws.search).hint_text("Search settings").desired_width(ui.available_width()));
                });
                if !ws.search.trim().is_empty() {
                    let found = settings::search(&ws.search);
                    if found.is_empty() {
                        ui.label(RichText::new("Nothing found.").weak());
                    }
                    for s in found {
                        row(ui, ws, s, "search", None);
                    }
                    return;
                }
                tab_buttons(ui, &Tab::PROCESS, &mut ws.tab);
                if !Tab::PROCESS.contains(&ws.tab) {
                    ws.tab = Tab::Quality;
                }
                tab_rows(ui, ws, ws.tab, ws.advanced, "panel");
            });
        });
    });
    leave
}

/// The color of a printer's state.
fn state_colour(st: super::send::State) -> Color32 {
    use super::send::State;
    match st {
        State::Printing | State::Preparing => ACCENT,
        State::Paused => CHANGED,
        State::Failed => WARN,
        State::Finished => Color32::from_rgb(30, 140, 60),
        State::Idle | State::Unknown => Color32::from_rgb(120, 126, 138),
    }
}

/// What the printer watched is doing, in a line under Printer: a dot of its
/// color, its state and how far the print is. A click opens the Printer
/// window. `big`: in that window, with the file and a bar.
fn status_line(ui: &mut egui::Ui, w: &super::send::Watch, big: bool) -> egui::Response {
    use super::send::State;
    let now = w.now();
    let (colour, text, tip) = match &now {
        None => (state_colour(State::Unknown), "Connecting...".to_string(), format!("Asking {} what it is doing", w.of.name)),
        Some(Ok(st)) => {
            let mut tip = format!("{}: {}", w.of.name, st.state.name());
            if !st.file.is_empty() {
                tip += &format!("\n{}", st.file);
            }
            (state_colour(st.state), st.short(), tip)
        }
        Some(Err(e)) => (WARN, "Not reachable".to_string(), e.clone()),
    };
    let size = if big { 15.0 } else { 11.5 };
    let r = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if !big {
            // Under the name of Printer (after its icon, as in `field_row`).
            ui.add_space(22.0 - ui.spacing().item_spacing.x);
        }
        let (dot, _) = ui.allocate_exact_size(vec2(size * 0.7, size), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), size * 0.3, colour);
        let t = RichText::new(text).size(size).color(if big { colour } else { Color32::from_rgb(70, 76, 88) });
        ui.add(egui::Label::new(if big { t.strong() } else { t }).truncate().sense(egui::Sense::click()))
    }).inner;
    if now.is_none() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
    }
    let r = r.on_hover_text(tip);
    if big {
        if let Some(Ok(st)) = &now {
            if !st.file.is_empty() {
                ui.label(RichText::new(&st.file).size(12.0));
            }
            if st.state.busy() || st.state == State::Finished {
                if let Some(p) = st.percent {
                    ui.add(egui::ProgressBar::new(p / 100.0).desired_height(12.0).fill(state_colour(st.state)).text(RichText::new(format!("{p:.0}%")).size(10.5)));
                }
            }
            let mut facts = vec![];
            if let Some((a, b)) = st.layer.filter(|_| st.state.busy()) {
                facts.push(format!("Layer {a} of {b}"));
            }
            if let Some(m) = st.left.filter(|m| *m > 0 && st.state.busy()) {
                facts.push(format!("{} left", super::send::minutes(m)));
            }
            let temp = |name: &str, t: Option<(f32, f32)>| t.map(|(a, b)| if b > 0.0 { format!("{name} {a:.0} / {b:.0} °C") } else { format!("{name} {a:.0} °C") });
            facts.extend(temp("Nozzle", st.nozzle));
            facts.extend(temp("Bed", st.bed));
            if !facts.is_empty() {
                ui.label(RichText::new(facts.join("    ")).size(11.5).color(Color32::from_rgb(90, 96, 108)));
            }
        }
        if let Some(Err(e)) = &now {
            ui.add(egui::Label::new(RichText::new(e).size(11.5).color(WARN)).wrap());
        }
    }
    r
}

/// Add Printer or Edit Printer: its name, its profile and how it is reached.
fn device_window(ctx: &egui::Context, ws: &mut PrintWs, cad: &mut Cad) {
    use super::send::{self, Kind as Conn};
    if ws.device.is_none() {
        return;
    }
    let profiles: Vec<(String, String)> = {
        let mut l: Vec<(String, String)> = ws
            .lib
            .of(Kind::Machine)
            .map(|p| {
                let head = match p.origin {
                    Origin::Own => "My presets".to_string(),
                    Origin::OrcaUser => "OrcaSlicer user presets".to_string(),
                    Origin::Mendy => "Generic".to_string(),
                    Origin::System => p.maker(),
                };
                (head, p.name.clone())
            })
            .collect();
        let rank = |h: &str| match h {
            "My presets" => 0,
            "OrcaSlicer user presets" => 1,
            "Generic" => 2,
            _ => 3,
        };
        l.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)).then(a.0.cmp(&b.0)));
        l.dedup();
        l
    };
    let watched = {
        let d = ws.device.as_ref().unwrap();
        ws.watch.as_ref().filter(|w| d.at.is_some_and(|k| send::saved().printers.get(k) == Some(&w.of)))
    };
    let d = ws.device.as_mut().unwrap();
    if let Some(r) = d.job.as_ref().and_then(|j| j.done()) {
        d.job = None;
        d.said = Some(r);
    }
    let title = if d.at.is_some() { "Edit Printer" } else { "Add Printer" };
    let (mut save, mut delete, mut close) = (false, false, false);
    crate::prompt::modal(ctx, "print_device", title, 440.0, |ui| {
        if let Some(w) = watched {
            status_line(ui, w, true);
            ui.add_space(4.0);
            ui.separator();
        }
        let c = &mut d.c;
        let filter = &mut d.filter;
        let field = |ui: &mut egui::Ui, icon: Icon, label: &str| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                crate::icons::paint(ui.painter(), r, icon, true);
                ui.label(label);
            });
        };
        egui::Grid::new("print_device_edit").num_columns(2).spacing([10.0, 6.0]).min_col_width(120.0).show(ui, |ui| {
            field(ui, Icon::Text, "Name");
            ui.add(egui::TextEdit::singleline(&mut c.name).desired_width(280.0));
            ui.end_row();
            field(ui, Icon::PrintSettings, "Profile");
            let shown = if c.profile.is_empty() { "(choose one)".to_string() } else { c.profile.clone() };
            egui::ComboBox::from_id_salt("print_device_profile").width(280.0).height(420.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                ui.add(egui::TextEdit::singleline(filter).hint_text("Search profiles").desired_width(f32::INFINITY));
                let f = filter.to_lowercase();
                let mut head = String::new();
                for (h, name) in profiles.iter().filter(|p| f.is_empty() || p.1.to_lowercase().contains(&f)) {
                    if *h != head {
                        head = h.clone();
                        ui.label(RichText::new(h).weak().size(11.5));
                    }
                    if ui.selectable_label(*name == c.profile, name).clicked() {
                        c.profile = name.clone();
                        filter.clear();
                    }
                }
            }).response.on_hover_text("OrcaSlicer's printer profile (machine preset): the bed, nozzle and G-code it is sliced for.");
            ui.end_row();
            field(ui, Icon::Badged(&Icon::Printer, Badge::Send), "Connection");
            egui::ComboBox::from_id_salt("print_device_kind").width(280.0).selected_text(c.kind.name()).show_ui(ui, |ui| {
                for k in Conn::ALL {
                    ui.selectable_value(&mut c.kind, k, k.name());
                }
            });
            ui.end_row();
            if c.kind.networked() {
                field(ui, Icon::Origin, "IP address");
                ui.add(egui::TextEdit::singleline(&mut c.host).hint_text("192.168.1.50").desired_width(280.0));
                ui.end_row();
                if c.kind != Conn::Bambu {
                    field(ui, Icon::Options, "Port");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut c.port).range(0..=65535));
                        ui.label(RichText::new(if c.kind == Conn::Moonraker { "0: 7125" } else { "0: 80" }).weak());
                    });
                    ui.end_row();
                }
                field(ui, Icon::Props, if c.kind == Conn::Bambu { "Access code" } else { "API key" });
                ui.add(egui::TextEdit::singleline(&mut c.code).password(true).hint_text(if c.kind == Conn::Moonraker { "Only when it asks for one" } else { "" }).desired_width(280.0));
                ui.end_row();
                if c.kind == Conn::Bambu {
                    ui.label("");
                    ui.checkbox(&mut c.newer, "P2S, H2D, H2S or newer");
                    ui.end_row();
                }
            }
        });
        ui.add(egui::Label::new(RichText::new(c.kind.about()).weak().size(11.0)).wrap());
        if let Some(j) = &d.job {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("{}: {}", j.what, j.told()));
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        match &d.said {
            Some(Ok(t)) => {
                ui.add(egui::Label::new(RichText::new(t).color(ACCENT)).wrap());
            }
            Some(Err(e)) => {
                ui.add(egui::Label::new(RichText::new(e).color(WARN)).wrap());
            }
            None => {}
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if d.c.kind.networked() && ui.add_enabled(d.job.is_none(), egui::Button::new("Test Connection").min_size(vec2(0.0, 28.0))).clicked() {
                d.said = None;
                d.job = Some(send::test(d.c.clone()));
            }
            if d.at.is_some() && ui.add(egui::Button::new("Delete").min_size(vec2(0.0, 28.0))).on_hover_text("Forget this printer").clicked() {
                delete = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::prompt::button(ui, "Cancel", false) {
                    close = true;
                }
                ui.add_enabled_ui(!d.c.name.trim().is_empty(), |ui| {
                    if crate::prompt::button(ui, if d.at.is_some() { "Save" } else { "Add" }, true) {
                        save = true;
                    }
                });
            });
        });
        if d.c.kind.networked() {
            ui.label(RichText::new("The access code or API key is kept on this computer, in Mendy CAD's settings.").weak().size(10.0));
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
    });
    let (at, c) = (d.at, d.c.clone());
    if save {
        let k = send::keep_printer(at, c.clone());
        cad.status = format!("{} is kept.", c.name);
        // A new printer, or the one printed on: chosen, with its profile.
        if at.is_none() || at == Some(send::saved().last) {
            use_printer(ws, cad, k);
        }
        close = true;
    }
    if delete {
        if let Some(k) = at {
            send::delete_printer(k);
            cad.status = format!("{} was forgotten.", c.name);
            ws.trays.clear();
        }
        close = true;
    }
    if save || delete {
        sync_manager(ws);
    }
    if close {
        ws.device = None;
    }
}

/// A row of one line laid from the right: what is added last gets the
/// room left, so nothing pushes the panel wider.
fn from_right<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW), egui::Layout::right_to_left(egui::Align::Center), add).inner
}

/// The filaments, as OrcaSlicer lists them: a numbered color (click it to
/// change it), the preset, and the settings of the first or a × to take one
/// away; then a button to add one (an AMS holds four).
fn filaments(ui: &mut egui::Ui, ws: &mut PrintWs) {
    let n = ws.filament_count();
    let mut remove = None;
    for i in 0..n {
        let mut edit = false;
        let editing = ws.editor == Some(Kind::Filament);
        split_row(
            ui,
            |ui| {
                colour_button(ui, ws, i);
                // Bambu Lab, from the AMS: the slot (also before it is read).
                let ams = !ws.trays.is_empty() || super::send::saved().options.use_ams && super::send::device().is_some_and(|c| c.kind == super::send::Kind::Bambu);
                if let Some(slot) = ws.plate.ams_slot(i).or(ams.then_some(i as i32)) {
                    slot_tag(ui, ws, i, slot);
                }
                preset_combo(ui, ws, Kind::Filament, i, ui.available_width());
            },
            |ui| {
                if i == 0 {
                    let tip = if n > 1 { "Filament settings: change them, save them as a preset of your own. They are the first filament's; the others print with their presets." } else { "Filament settings: change them, save them as a preset of your own" };
                    edit = icon_button(ui, Icon::Options, 18.0, None, editing, true, tip).clicked();
                } else {
                    let r = ui.add_sized([ACTION - 4.0, ROW], egui::Button::new(RichText::new("×").size(15.0).color(Color32::from_rgb(120, 126, 138))).frame(false));
                    if r.on_hover_text(format!("Take filament {} away: its parts get filament 1", i + 1)).clicked() {
                        remove = Some(i);
                    }
                }
            },
        );
        if edit {
            open_editor(ws, Kind::Filament);
        }
    }
    if let Some(i) = remove {
        ws.keep();
        ws.plate.remove_filament(i);
        ws.touch();
    }
    let can = n < doc::MAX_FILAMENTS;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let r = ui.add_enabled(can, egui::Button::new(RichText::new("+  Add Filament").size(12.0)).min_size(vec2(0.0, ROW)));
        if r.on_hover_text("Another filament: another color of the AMS, or one put in by hand at a color change").clicked() {
            ws.keep();
            ws.plate.add_filament();
            ws.touch();
        }
        let printer = super::send::device();
        let reading = ws.reading.is_some();
        let label = if reading { "Reading the AMS..." } else { "⟳  Sync from Printer" };
        let bambu = printer.as_ref().is_none_or(|c| c.kind == super::send::Kind::Bambu);
        let tip = match &printer {
            Some(c) if bambu => format!("The filaments loaded in {} at {} (its AMS and external spool): their presets, colors and slots. They are read on their own while it is connected, and again when a spool changes; this reads them now.", c.name, c.host.trim()),
            Some(c) => format!("{} is not a Bambu Lab printer: only those tell what is loaded. Choose another under Printer.", c.name),
            None => "Reads the filaments loaded in a Bambu Lab printer's AMS. Add the printer first (Printer).".into(),
        };
        let r = ui.add_enabled(!reading && bambu, egui::Button::new(RichText::new(label).size(12.0)).min_size(vec2(0.0, ROW)));
        if r.on_hover_text(tip).on_disabled_hover_text(format!("{} is not a Bambu Lab printer: only those tell what is loaded. Choose another under Printer.", printer.as_ref().map(|c| c.name.as_str()).unwrap_or_default())).clicked() {
            match printer {
                Some(c) => ws.reading = Some(super::send::read_loaded(c)),
                // No printer yet: the window where one is added.
                None => ws.device = Some(super::send::DeviceUi::new_printer(&profile_now(ws))),
            }
        }
        if reading {
            ui.spinner();
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    });
    if n > 1 {
        ui.add(egui::Label::new(RichText::new("Select parts and press 1–9 to print them with that filament.").size(11.0).color(Color32::from_rgb(110, 116, 128))).wrap());
    }
}

/// "Filaments" of a part of several colors (its appearances in the model):
/// a row for each color, and one for its faces of no appearance, each with
/// the filament that prints it. The square shows that filament's color, as
/// it will be printed; the small one at the left, the model's.
fn filament_rows(ui: &mut egui::Ui, ws: &mut PrintWs, id: u32) {
    let Some(item) = ws.plate.item(id).cloned() else { return };
    let colors = ws.item_look_colors(&item);
    let n = ws.filament_count().max(1);
    let names = ws.plate.filaments();
    let swatches: Vec<[f32; 3]> = (0..n).map(|i| ws.colour(i)).collect();
    let mut rows: Vec<Option<[u8; 3]>> = colors.iter().map(|c| Some(*c)).collect();
    if ws.plain_faces(&item) {
        rows.push(None);
    }
    let mut change: Option<(Option<[u8; 3]>, usize)> = None;
    for (k, row) in rows.iter().enumerate() {
        let now = match row {
            Some(c) => ws.look_filament(&item, *c).unwrap_or(item.filament),
            None => item.filament,
        }
        .min(n - 1);
        let auto = row.is_some_and(|c| ws.look_chosen(&item, c).is_none());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let lw = label_width(ui.available_width());
            let (r, resp) = ui.allocate_exact_size(vec2(lw, ROW), egui::Sense::hover());
            let ink = ui.visuals().text_color();
            if k == 0 {
                ui.painter().text(pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, "Filaments", egui::FontId::proportional(12.5), ink);
            }
            let tip = match row {
                Some(c) => {
                    let chip = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(14.0, 14.0));
                    ui.painter().rect(chip, 2.0, Color32::from_rgb(c[0], c[1], c[2]), Stroke::new(1.0, Color32::from_rgb(120, 126, 138)), egui::StrokeKind::Inside);
                    // An arrow from the model's color to the filament's.
                    let (y, x1) = (r.center().y, chip.right() + 4.0);
                    let stroke = Stroke::new(1.2, ink.gamma_multiply(0.7));
                    ui.painter().line_segment([pos2(x1, y), pos2(r.right() + 2.0, y)], stroke);
                    ui.painter().line_segment([pos2(r.right() - 1.0, y - 3.0), pos2(r.right() + 2.0, y)], stroke);
                    ui.painter().line_segment([pos2(r.right() - 1.0, y + 3.0), pos2(r.right() + 2.0, y)], stroke);
                    format!("The faces of this color in the model (#{:02X}{:02X}{:02X}) are printed with the filament beside it.", c[0], c[1], c[2])
                }
                None => {
                    ui.painter().text(pos2(r.right() - 2.0, r.center().y), egui::Align2::RIGHT_CENTER, "Other faces", egui::FontId::proportional(11.5), ink.gamma_multiply(0.75));
                    "The faces with no appearance in the model; also the part's filament (keys 1–9).".to_string()
                }
            };
            resp.on_hover_text(tip);
            field_box(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // The filament's color: what this is printed in.
                let (b, _) = ui.allocate_exact_size(vec2(22.0, 18.0), egui::Sense::hover());
                ui.painter().rect(b, 2.0, rgb(swatches[now]), Stroke::new(1.0, Color32::from_rgb(120, 126, 138)), egui::StrokeKind::Inside);
                number_on(ui.painter(), b, now, swatches[now]);
                let text = names.get(now).cloned().unwrap_or_default();
                let w = (ui.available_width() - 2.0).max(40.0);
                let r = egui::ComboBox::from_id_salt(("print_item_filaments", id, k)).width(w).truncate().selected_text(text).show_ui(ui, |ui| {
                    for f in 0..n {
                        let r = ui.horizontal(|ui| {
                            let (b, painter) = ui.allocate_painter(vec2(18.0, 16.0), egui::Sense::hover());
                            painter.rect_filled(b.rect, 2.0, rgb(swatches[f]));
                            number_on(&painter, b.rect, f, swatches[f]);
                            ui.selectable_label(f == now && !auto, names.get(f).cloned().unwrap_or_default())
                        });
                        if r.inner.clicked() {
                            change = Some((*row, f));
                        }
                    }
                });
                if auto {
                    r.response.on_hover_text("Found by its color: the filament nearest to it (or the part's). Choose one to keep it.");
                }
            });
        });
    }
    if let Some((row, f)) = change {
        match row {
            Some(c) => ws.set_look_filament(id, c, Some(f)),
            None => ws.set_filament(&[id], f),
        }
    }
    let missing = colors.iter().filter(|c| ws.look_chosen(&item, **c).is_none() && ws.look_filament(&item, **c).is_none()).count();
    if missing > 0 && n < doc::MAX_FILAMENTS {
        ui.horizontal(|ui| {
            ui.add_space(label_width(ui.available_width()) + 4.0);
            let r = ui.add(egui::Button::new(RichText::new(format!("+  Add Filaments for {missing} Color{}", if missing == 1 { "" } else { "s" })).size(12.0)).min_size(vec2(0.0, ROW - 4.0)));
            if r.on_hover_text("A filament of each color of this part that has none yet, in that color (the preset of the last filament).").clicked() {
                ws.add_look_filaments_of(Some(id));
            }
        });
    }
}

/// Where a filament is in the printer: "A1" (AMS 1, slot 1), "Ext".
fn slot_short(slot: i32) -> String {
    match slot {
        254 | 255 => "Ext".into(),
        s if (0..16).contains(&s) => format!("{}{}", (b'A' + (s / 4) as u8) as char, s % 4 + 1),
        s if (16..24).contains(&s) => format!("HT{}", s - 15),
        _ => "?".into(),
    }
}

/// Where filament `i` is in the printer, as a tag; a click chooses another
/// slot (those read from the printer, else every one).
fn slot_tag(ui: &mut egui::Ui, ws: &mut PrintWs, i: usize, slot: i32) {
    let b = egui::Button::new(RichText::new(slot_short(slot)).size(11.0).color(Color32::from_rgb(70, 76, 88))).fill(Color32::from_rgb(236, 238, 242)).stroke(Stroke::new(1.0, LINE)).corner_radius(3.0);
    let r = ui.add_sized([30.0, ROW - 2.0], b).on_hover_text(format!("In the printer: {}. Click to choose another slot.", super::send::slot_name(slot)));
    let mut slots: Vec<(i32, String)> = ws.trays.iter().map(|t| (t.slot, format!("{}  {}", slot_short(t.slot), if t.brand.is_empty() { &t.kind } else { &t.brand }))).collect();
    if slots.is_empty() {
        slots = (0..16).map(|k| (k, slot_short(k))).chain(std::iter::once((254, "Ext".to_string()))).collect();
    }
    let mut pick = None;
    egui::Popup::menu(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (k, name) in &slots {
                if ui.selectable_label(*k == slot, name).clicked() {
                    pick = Some(*k);
                }
            }
        });
    });
    if let Some(k) = pick.filter(|k| *k != slot) {
        let n = ws.filament_count();
        if ws.plate.ams.len() < n {
            ws.plate.ams = ws.ams_mapping();
        }
        ws.plate.ams[i] = k;
        // Where a filament comes from is not sliced: kept, not sliced again.
        ws.dirty = true;
    }
}

/// Sync from Printer, once the printer has answered.
fn poll_reading(ws: &mut PrintWs, cad: &mut Cad) {
    let Some(r) = ws.reading.as_ref().and_then(|r| r.done().map(|d| (d, r.from.clone()))) else { return };
    ws.reading = None;
    match r {
        (Ok(trays), from) if trays.is_empty() => cad.status = format!("{from} has no filament loaded."),
        (Ok(trays), from) => apply_trays(ws, cad, &trays, &from),
        (Err(e), from) => cad.notice = Some(crate::import_ui::Notice { title: format!("Filaments of {from}"), text: e, convert: None }),
    }
}

/// The spools a printer has loaded become the filaments (presets, colors,
/// slots).
fn apply_trays(ws: &mut PrintWs, cad: &mut Cad, trays: &[super::send::Tray], from: &str) {
    let n = ws.load_trays(trays);
    // Not read again and again when there is no printer preset.
    ws.trays = trays.to_vec();
    let in_ams = trays.iter().any(|t| t.slot < 254);
    let mut s = super::send::saved();
    if s.options.use_ams != in_ams {
        s.options.use_ams = in_ams;
        super::send::save(&s);
        if let Some(w) = ws.send.as_mut() {
            w.saved.options.use_ams = in_ams;
        }
    }
    cad.status = format!("{n} filament{} from {from}: {}.", if n == 1 { "" } else { "s" }, trays.iter().map(|t| format!("{} {}", slot_short(t.slot), t.kind)).collect::<Vec<_>>().join(", "));
}

/// A filament's color with its number on it; a click opens the color picker.
fn colour_button(ui: &mut egui::Ui, ws: &mut PrintWs, i: usize) -> egui::Response {
    // In sRGB, as the colors are kept ("#RRGGBB").
    let c = ws.colour(i);
    let mut b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    let r = ui.scope(|ui| {
        ui.spacing_mut().interact_size = vec2(26.0, ROW);
        egui::color_picker::color_edit_button_srgb(ui, &mut b)
    }).inner;
    let c = b.map(|v| v as f32 / 255.0);
    if r.changed() {
        ws.set_colour(i, c);
        ws.touch();
    }
    ui.painter().rect_stroke(r.rect, 2.0, Stroke::new(1.0, Color32::from_rgb(120, 126, 138)), egui::StrokeKind::Inside);
    number_on(ui.painter(), r.rect, i, c);
    r.on_hover_text(format!("Filament {}: click to change its color", i + 1))
}

/// The number of a filament on its color, in black or white to be read.
fn number_on(painter: &egui::Painter, rect: Rect, i: usize, c: [f32; 3]) {
    let light = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2] > 0.55;
    let ink = if light { Color32::from_rgb(20, 20, 24) } else { Color32::WHITE };
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, (i + 1).to_string(), egui::FontId::proportional(11.5), ink);
}

/// A filament's color as a small numbered square.
fn swatch(ui: &mut egui::Ui, at: Rect, ws: &PrintWs, i: usize) {
    let c = ws.colour(i);
    ui.painter().rect(at, 2.0, rgb(c), Stroke::new(1.0, Color32::from_rgb(120, 126, 138)), egui::StrokeKind::Inside);
    number_on(ui.painter(), at, i, c);
}

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb((c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8)
}

/// The tabs of the settings: one row of buttons as wide as each other.
fn tab_buttons(ui: &mut egui::Ui, tabs: &[Tab], now: &mut Tab) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.spacing_mut().button_padding = vec2(1.0, 1.0);
        let w = ((ui.available_width() - 2.0 * (tabs.len() as f32 - 1.0)) / tabs.len() as f32).floor().max(36.0);
        for t in tabs {
            let on = *now == *t;
            let text = RichText::new(t.name()).size(11.5).color(if on { Color32::WHITE } else { Color32::from_rgb(40, 44, 52) });
            let b = egui::Button::new(text).fill(if on { ACCENT } else { Color32::from_rgb(232, 235, 240) }).stroke(Stroke::new(1.0, if on { ACCENT } else { LINE })).corner_radius(3.0);
            if ui.add_sized([w, 24.0], b).clicked() {
                *now = *t;
            }
        }
    });
    ui.add_space(2.0);
}

/// The settings of a tab, under their group's name.
fn tab_rows(ui: &mut egui::Ui, ws: &mut PrintWs, tab: Tab, advanced: bool, place: &'static str) {
    // The settings in their groups, in order.
    let mut groups: Vec<(&'static str, Vec<&'static Setting>)> = vec![];
    for s in settings::of_tab(tab, advanced) {
        match groups.last_mut() {
            Some((g, v)) if *g == s.group => v.push(s),
            _ => groups.push((s.group, vec![s])),
        }
    }
    for (group, list) in groups {
        // A group folds, as the groups of a plugin's dialog; it stays as it was left.
        let id = ui.make_persistent_id(("print_group", place, tab.name(), group));
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true)
            .show_header(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                crate::icons::paint(ui.painter(), r.shrink(1.0), group_icon(group), true);
                let changed = list.iter().any(|s| ws.plate.changes.contains_key(s.key));
                let text = RichText::new(group).strong().size(12.5);
                let l = ui.label(if changed { text.color(CHANGED) } else { text });
                if changed {
                    l.on_hover_text("Some of these are changed from the preset");
                }
            })
            .body(|ui| {
                for s in list {
                    row(ui, ws, s, place, None);
                }
            });
    }
}

/// The icon of a group of settings.
fn group_icon(group: &str) -> Icon {
    match group {
        "Layer height" | "Other layers" => Icon::Slice,
        "Line width" => Icon::Line,
        "Seam" => Icon::SplitLine,
        "Precision" => Icon::Measure,
        "Wall generator" | "Walls" => Icon::Shell,
        "Ironing" | "Sparse infill" => Icon::FillPattern,
        "Fuzzy skin" => Icon::Wrap,
        "Top/bottom shells" => Icon::Thicken,
        "First layer" | "Bed" | "Bed adhesion" | "Bed temperature" => Icon::Bed,
        "Travel" | "Motion" => Icon::Move,
        "Support" | "Tree support" => Icon::Rib,
        "Raft" => Icon::SheetBase,
        "Prime tower" => Icon::Boss,
        "Cooling" => Icon::Vent,
        "Filament" | "Flow" => Icon::Filament,
        "Temperature" => Icon::Curvature,
        "Extruder" => Icon::Printer,
        "Firmware" => Icon::Config,
        "G-code" => Icon::Gcode,
        "Retraction" => Icon::Undo,
        _ => Icon::Options,
    }
}

/// Height of a row of the panel, as the PropertyManager's fields.
const ROW: f32 = 22.0;
/// Room kept at the right of each row for the arrow back to the preset.
/// The column at the right of every row of the panel: a setting's ↺, a
/// preset's ⚙, a filament's ×. Fields end where it starts, all alike.
const ACTION: f32 = 24.0;
const RESET: f32 = ACTION;

/// A row of the panel: the name in a column at the left (as wide in every
/// row, so the fields line up), the field filling the rest.
fn field_row<R>(ui: &mut egui::Ui, label: RichText, icon: Option<Icon>, tip: &str, field: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let lw = label_width(ui.available_width());
        let (mut r, resp) = ui.allocate_exact_size(vec2(lw, ROW), egui::Sense::hover());
        // An icon before the name, as in OrcaSlicer's panel.
        if let Some(icon) = icon {
            crate::icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 9.0, r.center().y), vec2(16.0, 16.0)), icon, true);
            r.min.x += 22.0;
        }
        let mut name = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        name.add(egui::Label::new(label.size(12.5)).truncate().selectable(false));
        if !tip.is_empty() {
            resp.on_hover_text(tip);
        }
        field(ui)
    })
    .inner
}

/// The names' column of the rows of a panel `width` wide.
fn label_width(width: f32) -> f32 {
    (width * 0.40).clamp(80.0, 170.0)
}

/// A row in two: what is in it, up to the action column, and the action
/// (a button) at the right of that column.
fn split_row<R>(ui: &mut egui::Ui, main: impl FnOnce(&mut egui::Ui) -> R, action: impl FnOnce(&mut egui::Ui)) -> R {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::hover());
    let cut = rect.right() - ACTION;
    let mut a = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(cut, rect.top()), rect.max)).layout(egui::Layout::right_to_left(egui::Align::Center)));
    action(&mut a);
    let mut m = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(rect.min, pos2(cut, rect.bottom()))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    m.spacing_mut().item_spacing.x = 4.0;
    main(&mut m)
}

/// The action column after a field (in a row of `field_row`): what is in
/// it stands at the right.
fn action_cell(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(ACTION), ROW), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
    add(&mut child);
}

/// The room for a field: the row's rest, less the reset arrow's.
fn field_box<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let w = (ui.available_width() - RESET).max(60.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, ROW), egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.spacing_mut().interact_size.y = ROW;
    add(&mut child)
}

/// A step that reads well (1, 2 or 5 times a power of ten) near `x`.
fn nice_step(x: f64) -> f64 {
    if !(x > 0.0) {
        return 1.0;
    }
    let p = 10f64.powf(x.log10().floor());
    let m = x / p;
    p * if m < 1.5 { 1.0 } else if m < 3.5 { 2.0 } else if m < 7.5 { 5.0 } else { 10.0 }
}

/// The PropertyManager's number box (with its arrows) for a value of the
/// printing. Lengths stay in mm: printers work in mm, whatever the model.
fn spin(ui: &mut egui::Ui, key: impl std::hash::Hash + std::fmt::Debug, v: &mut f64, step: f64, range: std::ops::RangeInclusive<f64>, unit: &str) -> bool {
    use std::hash::{Hash, Hasher};
    // The key says where it is too: a setting can be in more than one place
    // (the Printer group and the Others tab, the panel and the window), and
    // the Ui of a group has the id of the next one's.
    let id = egui::Id::new(("print_spin", key));
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut h);
    // "mm" would be shown in the document's units.
    let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    crate::ui::spin_box(ui, id, v, h.finish() as usize, step / 2.0, Some(step), range, &unit)
}

/// One setting: its name (orange when changed), its value, and the arrow
/// back to the preset's value.
fn row(ui: &mut egui::Ui, ws: &mut PrintWs, s: &Setting, place: &'static str, icon: Option<Icon>) {
    let now = ws.value(s.key);
    let changed = ws.plate.changes.contains_key(s.key);
    let base = ws.base(s.key);
    let mut new: Option<String> = None;
    let tip = if s.tip.is_empty() { s.key.to_string() } else { format!("{}\n\n{}", s.tip, s.key) };
    let label = RichText::new(s.label).color(if changed { CHANGED } else { Color32::from_rgb(30, 32, 36) });
    let reset = |ui: &mut egui::Ui, new: &mut Option<String>| {
        if changed {
            let r = ui.add_sized([RESET - ui.spacing().item_spacing.x, ROW], egui::Button::new(RichText::new("↺").size(14.0).color(CHANGED)).frame(false));
            if r.on_hover_text(format!("Back to the preset's value: {}", settings::shown(s, &base))).clicked() {
                *new = Some(base.clone());
            }
        }
    };
    if let Widget::Code = s.ui {
        // G-code: the name above, the text the whole width below.
        field_row(ui, label, icon, &tip, |ui| reset(ui, &mut new));
        let id = egui::Id::new(("print_code", place, s.key));
        let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| now.clone());
        let r = ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_rows(5).desired_width(f32::INFINITY));
        if r.changed() {
            ui.data_mut(|d| d.insert_temp(id, text.clone()));
        }
        if r.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id));
            if text != now {
                new = Some(text);
            }
        }
    } else {
        field_row(ui, label, icon, &tip, |ui| {
            field_box(ui, |ui| match s.ui {
                Widget::Number { unit, min, max } => {
                    // A width as a share of the nozzle ("105%"), in mm.
                    let nozzle = number_of(&ws.value("nozzle_diameter")).filter(|d| *d > 0.0).unwrap_or(0.4);
                    let v = match now.trim().strip_suffix('%') {
                        Some(p) if unit == "mm" => p.trim().parse::<f64>().ok().map(|p| (p / 100.0 * nozzle * 1000.0).round() / 1000.0),
                        _ => number_of(&now),
                    };
                    match v {
                        // Not set: OrcaSlicer's own value, or (a width, or 0 where
                        // 0 cannot be) one it works out from the nozzle.
                        None | Some(0.0) if v.is_none() || min > 0.0 => {
                            let auto = v.is_some() || s.key.contains("line_width");
                            let (word, tip) = if auto { ("Auto", "OrcaSlicer works it out (from the nozzle). Click to set it yourself.") } else { ("Default", "Not in the preset: OrcaSlicer uses its own value. Click to set it yourself.") };
                            let r = ui.add_sized(ui.available_size(), egui::Button::new(RichText::new(word).color(Color32::from_rgb(110, 116, 128))).fill(Color32::WHITE).stroke(Stroke::new(1.0, Color32::from_rgb(160, 168, 180))).corner_radius(0.0));
                            if r.on_hover_text(tip).clicked() {
                                let start = if s.key.contains("line_width") { (nozzle * 1.05 * 100.0).round() / 100.0 } else { min };
                                new = Some(num(start.clamp(min, max)));
                            }
                        }
                        v => {
                            let mut v = v.unwrap_or(0.0).clamp(min, max);
                            if spin(ui, (place, s.key), &mut v, nice_step((max - min) / 100.0), min..=max, unit) {
                                new = Some(num(v));
                            }
                        }
                    }
                }
                Widget::Count { min, max } => {
                    let mut v = number_of(&now).unwrap_or(min as f64).round();
                    if spin(ui, (place, s.key), &mut v, 1.0, min as f64..=max as f64, "") {
                        new = Some((v.round() as i64).to_string());
                    }
                }
                Widget::Percent => {
                    let mut v = number_of(&now).unwrap_or(0.0);
                    if spin(ui, (place, s.key), &mut v, 5.0, 0.0..=100.0, "%") {
                        new = Some(format!("{}%", num(v)));
                    }
                }
                Widget::Bool => {
                    let mut b = now == "1" || now == "true";
                    if ui.checkbox(&mut b, "").changed() {
                        new = Some(if b { "1" } else { "0" }.into());
                    }
                }
                Widget::Choice(list) => {
                    let text = if now.is_empty() { list.first().map_or("", |c| c.1).to_string() } else { settings::shown(s, &now) };
                    ui.spacing_mut().interact_size.y = ROW;
                    egui::ComboBox::from_id_salt(format!("print_choice_{place}_{}", s.key)).width(ui.available_width()).truncate().selected_text(text).show_ui(ui, |ui| {
                        for (k, l) in list {
                            if ui.selectable_label(now == *k, *l).clicked() {
                                new = Some(k.to_string());
                            }
                        }
                    });
                }
                Widget::Bed => {
                    let ([mut w, mut d, _], _) = ws.bed();
                    // Two boxes, the × and two gaps fill the row, no more.
                    let gap = ui.spacing().item_spacing.x;
                    let half = ((ui.available_width() - 10.0 - 2.0 * gap) / 2.0).max(40.0);
                    let a = ui.allocate_ui(vec2(half, ROW), |ui| spin(ui, (place, "bed_w"), &mut w, 10.0, 10.0..=2000.0, "mm")).inner;
                    ui.add_sized([10.0, ROW], egui::Label::new("×"));
                    let b = ui.allocate_ui(vec2(half, ROW), |ui| spin(ui, (place, "bed_d"), &mut d, 10.0, 10.0..=2000.0, "mm")).inner;
                    if a || b {
                        let (w, d) = (num(w), num(d));
                        new = Some(format!("0x0,{w}x0,{w}x{d},0x{d}"));
                    }
                }
                Widget::Code => {}
            });
            reset(ui, &mut new);
        });
    }
    if let Some(v) = new {
        ws.keep();
        ws.set(s.key, v);
        if matches!(s.key, "printable_area" | "printable_height") {
            ws.touch();
            ws.fit = true;
        }
    }
}

/// The presets of a kind that go with the printer, under where they come from.
fn preset_combo(ui: &mut egui::Ui, ws: &mut PrintWs, kind: Kind, slot: usize, width: f32) {
    let now = if kind == Kind::Filament { ws.filament_preset(slot) } else { ws.preset(kind) }.map(|p| p.name.clone()).unwrap_or_else(|| "(none)".into());
    let machine = ws.preset(Kind::Machine).cloned();
    let filter = ws.filter.to_lowercase();
    let mut list: Vec<(String, String)> = ws
        .lib
        .of(kind)
        .filter(|p| machine.as_ref().is_none_or(|m| p.fits(m)))
        .filter(|p| filter.is_empty() || p.name.to_lowercase().contains(&filter))
        .map(|p| {
            let head = match p.origin {
                Origin::Own => "My presets".to_string(),
                Origin::OrcaUser => "OrcaSlicer user presets".to_string(),
                Origin::Mendy => "Generic".to_string(),
                Origin::System => p.maker(),
            };
            (head, p.name.clone())
        })
        .collect();
    let rank = |h: &str| match h {
        "My presets" => 0,
        "OrcaSlicer user presets" => 1,
        "Generic" => 2,
        _ => 3,
    };
    list.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)).then(a.0.cmp(&b.0)));
    list.dedup();
    let changed = slot == 0 && ws.plate.changes.keys().any(|k| settings::find(k).is_some_and(|s| s.kind == kind));
    let shown = if changed { format!("{now} *") } else { now.clone() };
    let mut pick: Option<String> = None;
    egui::ComboBox::from_id_salt(("print_preset", kind as u8, slot)).width(width).height(440.0).truncate().selected_text(shown).show_ui(ui, |ui| {
        ui.add(egui::TextEdit::singleline(&mut ws.filter).hint_text("Search presets").desired_width(f32::INFINITY));
        let mut head = String::new();
        for (h, name) in &list {
            if *h != head {
                head = h.clone();
                ui.label(RichText::new(h).weak().size(11.5));
            }
            if ui.selectable_label(*name == now, name).clicked() {
                pick = Some(name.clone());
            }
        }
    });
    if let Some(n) = pick {
        ws.filter.clear();
        if kind == Kind::Filament && slot > 0 {
            ws.keep();
            if let Some(f) = ws.plate.more_filaments.get_mut(slot - 1) {
                *f = n;
            }
            ws.touch();
        } else {
            choose(ws, kind, &n);
        }
    }
}

/// Another preset; the changes made to the one before are dropped.
fn choose(ws: &mut PrintWs, kind: Kind, name: &str) {
    ws.keep();
    ws.plate.changes.retain(|k, _| settings::find(k).is_none_or(|s| s.kind != kind));
    match kind {
        Kind::Machine => ws.plate.printer = name.into(),
        Kind::Filament => ws.plate.filament = name.into(),
        Kind::Process => ws.plate.process = name.into(),
    }
    if kind == Kind::Machine {
        let m = ws.preset(Kind::Machine).cloned();
        for k in [Kind::Filament, Kind::Process] {
            // The printer's own choice, as OrcaSlicer does: in place of one
            // that does not fit, or of Mendy's generic one.
            let default = m.as_ref().and_then(|m| m.get(if k == Kind::Filament { "default_filament_profile" } else { "default_print_profile" })).unwrap_or_default();
            let own_default = ws.lib.find(k, &default).zip(m.as_ref()).is_some_and(|(p, m)| p.fits(m));
            let generic = ws.preset(k).zip(m.as_ref()).is_some_and(|(p, m)| generic_for(p, m));
            if ws.preset(k).zip(m.as_ref()).is_none_or(|(p, m)| !p.fits(m)) || (generic && own_default) {
                if let Some(p) = ws.lib.pick(k, &default, m.as_ref()) {
                    let n = p.name.clone();
                    match k {
                        Kind::Filament => ws.plate.filament = n,
                        _ => ws.plate.process = n,
                    }
                }
            }
        }
        // The other filaments too, as the first when theirs do not fit or
        // are Mendy's generic ones.
        let first = ws.plate.filament.clone();
        for f in ws.plate.more_filaments.iter_mut() {
            if ws.lib.find(Kind::Filament, f).zip(m.as_ref()).is_none_or(|(p, m)| !p.fits(m) || generic_for(p, m)) {
                *f = first.clone();
            }
        }
        ws.fit = true;
    }
    ws.touch();
}

/// A preset not made for this printer as such: Mendy's own, another maker's,
/// or a maker's "Generic ..." one. A new printer brings its own in place of it.
fn generic_for(p: &mendy_document::print::presets::Preset, m: &mendy_document::print::presets::Preset) -> bool {
    p.origin == Origin::Mendy || (p.origin == Origin::System && p.vendor != m.vendor) || p.name.starts_with("Generic ")
}

fn objects(ui: &mut egui::Ui, ws: &mut PrintWs, cad: &mut Cad) {
    let ctrl = ui.input(|i| i.modifiers.command);
    let mut items: Vec<(u32, String, bool, Option<usize>)> = ws.plate.items.iter().map(|i| (i.id, i.name.clone(), ws.off_bed(i), ws.bed_of(i))).collect();
    // By bed, under its name, when there are several (those on none last).
    let several = ws.plate.bed_count() > 1;
    if several {
        items.sort_by_key(|i| i.3.unwrap_or(usize::MAX));
    }
    let mut last: Option<Option<usize>> = None;
    for (id, name, off, bed) in &items {
        if several && last != Some(*bed) {
            last = Some(*bed);
            let title = bed.map_or("On no bed".to_string(), |k| format!("Bed {}", k + 1));
            let on = *bed == Some(ws.active());
            let r = ui.add(egui::Label::new(RichText::new(title).size(11.5).strong().color(if on { ACCENT } else { Color32::from_rgb(110, 116, 126) })).sense(egui::Sense::click()));
            if let (true, Some(k)) = (r.clicked(), bed) {
                ws.plate.active = *k;
                ws.fit = true;
            }
        }
        let picked = ws.selected.contains(id);
        // A row as in the FeatureManager tree: the whole width, an icon.
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), egui::Sense::click());
        if picked {
            ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(204, 228, 247));
        } else if r.hovered() {
            ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(229, 241, 251));
        }
        crate::icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(16.0, 16.0)), Icon::Part, true);
        // The filaments it is printed with (several for a part of several colors).
        let used = ws.plate.item(*id).map(|i| ws.item_filaments(i)).unwrap_or_default();
        let shown = if ws.filament_count() > 1 || used.len() > 1 { used.len().min(6) } else { 0 };
        for (k, f) in used.iter().rev().take(shown).enumerate() {
            swatch(ui, Rect::from_center_size(pos2(rect.right() - 12.0 - 20.0 * k as f32, rect.center().y), vec2(18.0, 16.0)), ws, *f);
        }
        // The name up to the squares, cut short with "…" when it is longer.
        let ink = if *off { WARN } else { Color32::from_rgb(30, 32, 36) };
        let text = if *off { format!("{name}   (off the bed)") } else { name.clone() };
        let right = if shown > 0 { rect.right() - 12.0 - 20.0 * (shown - 1) as f32 - 9.0 - 6.0 } else { rect.right() - 4.0 };
        let mut job = egui::text::LayoutJob::single_section(text.clone(), egui::TextFormat::simple(egui::FontId::proportional(12.5), ink));
        job.wrap = egui::text::TextWrapping::truncate_at_width((right - rect.left() - 26.0).max(12.0));
        let g = ui.painter().layout_job(job);
        let cut = g.elided;
        ui.painter_at(rect).galley(pos2(rect.left() + 26.0, rect.center().y - g.size().y / 2.0), g, ink);
        let r = if cut { r.on_hover_text(text) } else { r };
        if r.clicked() {
            if ctrl {
                if picked {
                    ws.selected.retain(|x| x != id);
                } else {
                    ws.selected.push(*id);
                }
            } else {
                ws.selected = vec![*id];
            }
            ws.version += 1;
        }
        r.context_menu(|ui| {
            if !ws.selected.contains(id) {
                ws.selected = vec![*id];
                ws.version += 1;
            }
            item_actions(ui, ws);
        });
    }
    if items.is_empty() {
        let hint = if ws.is_tab() { "Nothing on the beds. In a part, right-click a body ▸ Post Process ▸ 3D Printing to send it here." } else { "Nothing on the plate. Add Part puts one on it." };
        ui.label(RichText::new(hint).weak());
    }
    if ws.selected.is_empty() {
        return;
    }
    // Where the picked ones are, how they are turned and how large.
    let ids = ws.selected.clone();
    let mut all: Option<(DVec3, DVec3)> = None;
    for i in ws.plate.items.iter().filter(|i| ids.contains(&i.id)) {
        if let Some((a, b)) = ws.bounds(i) {
            all = Some(all.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
        }
    }
    let Some((a, b)) = all else { return };
    ui.add_space(6.0);
    let mid = (a + b) / 2.0;
    // On the bed it is on (the first picked's).
    let x0 = ws.plate.items.iter().filter(|i| ids.contains(&i.id)).find_map(|i| ws.bed_of(i)).map_or(0.0, |k| ws.bed_x(k));
    let (mut x, mut y) = (mid.x - x0, -mid.z);
    let dim = |t: &str| RichText::new(t).color(Color32::from_rgb(30, 32, 36));
    let cx = field_row(ui, dim("Position X"), None, "Where the middle of the selected parts is on the bed", |ui| field_box(ui, |ui| spin(ui, "pos_x", &mut x, 1.0, -10000.0..=10000.0, "mm")));
    let cy = field_row(ui, dim("Position Y"), None, "Where the middle of the selected parts is on the bed", |ui| field_box(ui, |ui| spin(ui, "pos_y", &mut y, 1.0, -10000.0..=10000.0, "mm")));
    if cx || cy {
        ws.keep();
        let shift = DVec3::new(x + x0 - mid.x, 0.0, -y - mid.z);
        for i in ws.plate.items.iter_mut().filter(|i| ids.contains(&i.id)) {
            i.pose.t += shift;
        }
        ws.touch();
    }
    let n = ws.filament_count();
    // A part of several colors: a filament for each.
    let colored = ids.len() == 1 && ws.plate.item(ids[0]).is_some_and(|i| !ws.item_look_colors(i).is_empty());
    if colored {
        filament_rows(ui, ws, ids[0]);
    } else if n > 1 {
        let first = ws.plate.item(ids[0]).map_or(0, |i| i.filament);
        let same = ids.iter().all(|id| ws.plate.item(*id).is_none_or(|i| i.filament == first));
        let mut pick = None;
        field_row(ui, dim("Filament"), None, "Which filament prints the selected parts (keys 1–9)", |ui| {
            field_box(ui, |ui| {
                let text = if same { format!("{}  {}", first + 1, ws.plate.filaments()[first]) } else { "(several)".into() };
                crate::ui::combo(ui, "print_item_filament", &text, |ui| {
                    for (k, name) in ws.plate.filaments().iter().enumerate() {
                        let r = ui.selectable_label(same && k == first, format!("      {}  {name}", k + 1));
                        swatch(ui, Rect::from_center_size(pos2(r.rect.left() + 11.0, r.rect.center().y), vec2(16.0, 14.0)), ws, k);
                        if r.clicked() {
                            pick = Some(k);
                        }
                    }
                });
            })
        });
        if let Some(k) = pick {
            ws.set_filament(&ids, k);
        }
    }
    if ids.len() == 1 {
        let mut sc = ws.plate.item(ids[0]).map_or(1.0, |i| i.scale) * 100.0;
        if field_row(ui, dim("Scale"), None, "As large as the model: 100 %", |ui| field_box(ui, |ui| spin(ui, "scale", &mut sc, 5.0, 1.0..=10000.0, "%"))) {
            ws.keep();
            ws.scale(ids[0], sc / 100.0);
        }
    }
    field_row(ui, dim("Turn 90°"), None, "About the bed's X, Y (toward the back) or Z (up) axis", |ui| {
        field_box(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let w = (ui.available_width() - 4.0) / 3.0;
            // Axes of the bed: X, Y (toward the back), Z (up).
            for (label, axis) in [("X", DVec3::X), ("Y", DVec3::NEG_Z), ("Z", DVec3::Y)] {
                if ui.add_sized([w, ROW], egui::Button::new(format!("↻ {label}"))).on_hover_text(format!("About the bed's {label} axis")).clicked() {
                    ws.keep();
                    for id in &ids {
                        ws.turn(*id, DQuat::from_axis_angle(axis, std::f64::consts::FRAC_PI_2));
                    }
                }
            }
        })
    });
    let size = b - a;
    let mm = |v: f64| num((v * 10.0).round() / 10.0);
    field_row(ui, dim("Size"), None, "Of the selected parts, as they lie: X × Y × Z", |ui| {
        ui.add(egui::Label::new(RichText::new(format!("{} × {} × {} mm", mm(size.x), mm(size.z), mm(size.y))).color(Color32::from_rgb(90, 96, 108))).truncate());
    });
    let _ = cad;
}

/// Delete, Copy, Auto-orient, Center: for the picked items.
fn item_actions(ui: &mut egui::Ui, ws: &mut PrintWs) {
    let ids = ws.selected.clone();
    if crate::icons::menu_item(ui, "Delete").clicked() {
        ws.keep();
        ws.delete(&ids);
        ui.close();
    }
    if crate::icons::menu_item(ui, "Copy").clicked() {
        ws.keep();
        ws.copy(&ids);
        ui.close();
    }
    if crate::icons::menu_item(ui, "Auto-orient").clicked() {
        ws.keep();
        for id in &ids {
            ws.orient(*id);
        }
        ui.close();
    }
    if crate::icons::menu_item(ui, "Lay on Face").clicked() {
        ws.lay_face = true;
        ui.close();
    }
    if crate::icons::menu_item(ui, "Center").clicked() {
        ws.keep();
        ws.center(&ids);
        ui.close();
    }
    let is = |w: &PrintWs, whole: bool| w.plate.items.iter().any(|i| ids.contains(&i.id) && matches!(i.source, mendy_document::print::Source::Part | mendy_document::print::Source::Group(_)) == whole);
    let (pieces, whole) = if ws.assembly { ("Components", "Assembly") } else { ("Bodies", "Part") };
    let picked = ws.plate.items.iter().filter(|i| ids.contains(&i.id)).count();
    if ws.can_split() || picked > 1 {
        ui.separator();
    }
    if ws.can_split() {
        if is(ws, true) && crate::icons::menu_item(ui, &format!("Split to {pieces}")).on_hover_text(format!("Each of the {} apart, standing on the bed.", pieces.to_lowercase())).clicked() {
            ws.keep();
            ws.split(&ids);
            ui.close();
        }
        if is(ws, false) && ws.meshes.contains_key(&mendy_document::print::Source::Part) && crate::icons::menu_row(ui, Some(Icon::Part), true, &format!("Join into Whole {whole}")).on_hover_text(format!("All the {} together again, as they are in the model.", pieces.to_lowercase())).clicked() {
            ws.keep();
            ws.whole();
            ui.close();
        }
    }
    if picked > 1 && crate::icons::menu_item(ui, "Join Selected").on_hover_text("The selected ones as one object, placed as they are in the model to each other.").clicked() {
        ws.keep();
        ws.join(&ids);
        ui.close();
    }
    // To another bed (a new one: where there is room).
    if ws.is_tab() {
        let now: Vec<Option<usize>> = ws.plate.items.iter().filter(|i| ids.contains(&i.id)).map(|i| ws.bed_of(i)).collect();
        let n = ws.plate.bed_count();
        ui.separator();
        for k in 0..=n {
            if k < n && now.iter().all(|b| *b == Some(k)) {
                continue;
            }
            let label = if k == n { "Move to a New Bed".to_string() } else { format!("Move to Bed {}", k + 1) };
            if crate::icons::menu_item(ui, &label).clicked() {
                ws.keep();
                if k == n {
                    ws.plate.beds = n + 1;
                }
                for id in &ids {
                    ws.place(*id, k);
                }
                ws.fit = true;
                ui.close();
            }
        }
    }
    let names = ws.plate.filaments();
    if names.len() > 1 {
        ui.separator();
        for (k, name) in names.iter().enumerate() {
            let r = ui.button(format!("      Filament {}: {name}", k + 1));
            swatch(ui, Rect::from_center_size(pos2(r.rect.left() + 13.0, r.rect.center().y), vec2(16.0, 14.0)), ws, k);
            if r.clicked() {
                ws.set_filament(&ids, k);
                ui.close();
            }
        }
    }
}

/// Panels over the viewport that stay under the windows (in the
/// background layer) and still take the mouse.
pub const OVERLAYS: [&str; 4] = ["print_legend", "print_layers", "print_moves", "print_unsliced"];

/// Lay on Face: the sides each part (the selected ones, or all) can stand on.
fn stand_faces(ws: &mut PrintWs) {
    if ws.stand.as_ref().is_some_and(|s| s.0 == ws.version) {
        return;
    }
    let mut all = vec![];
    for item in &ws.plate.items {
        if !ws.selected.is_empty() && !ws.selected.contains(&item.id) {
            continue;
        }
        if let Some(m) = ws.mesh(item) {
            all.extend(doc::standing_faces(item, m, 40).into_iter().map(|f| (item.id, f)));
        }
    }
    ws.stand = Some((ws.version, all));
}

/// The sides that face the eye, far ones first: (item, normal, triangles on
/// the screen, depth). A side facing the eye has all of its part behind it,
/// so its own part never hides it.
fn stand_shown(ws: &PrintWs, vi: &crate::view::ViewInfo) -> Vec<(u32, DVec3, Vec<[Pos2; 3]>, f32)> {
    let Some((_, faces)) = &ws.stand else { return vec![] };
    let mut v: Vec<_> = faces
        .iter()
        .filter_map(|(id, f)| {
            let t = &f.triangles[0];
            let c = ((t[0] + t[1] + t[2]) / 3.0).as_vec3();
            let look = match vi.eye {
                Some(e) => c - (vi.target - vi.forward() * e),
                None => vi.forward(),
            };
            if f.normal.as_vec3().dot(look) >= -1e-4 * look.length() {
                return None;
            }
            let on = |p: DVec3| {
                let q = vi.to_screen_d(p);
                pos2(q.x, q.y)
            };
            Some((*id, f.normal, f.triangles.iter().map(|t| t.map(on)).collect(), vi.depth(c)))
        })
        .collect();
    v.sort_by(|a, b| b.3.total_cmp(&a.3));
    v
}

fn inside(p: Pos2, t: &[Pos2; 3]) -> bool {
    let side = |a: Pos2, b: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
    let (d0, d1, d2) = (side(t[0], t[1]), side(t[1], t[2]), side(t[2], t[0]));
    !((d0 < 0.0 || d1 < 0.0 || d2 < 0.0) && (d0 > 0.0 || d1 > 0.0 || d2 > 0.0))
}

/// The nearest side shown under the mouse: (item, normal).
fn stand_hit(ws: &PrintWs, vi: &crate::view::ViewInfo, s: Vec2) -> Option<(u32, DVec3)> {
    let p = pos2(s.x, s.y);
    stand_shown(ws, vi).into_iter().rev().find(|f| f.2.iter().any(|t| inside(p, t))).map(|f| (f.0, f.1))
}

/// The sides drawn over the parts, as OrcaSlicer's Lay on Face shows them;
/// the one under the mouse stands out.
fn draw_stand(ctx: &egui::Context, vp: Rect, ws: &mut PrintWs, vi: &crate::view::ViewInfo) {
    stand_faces(ws);
    let shown = stand_shown(ws, vi);
    let hover = ctx.pointer_latest_pos().filter(|p| vp.contains(*p) && ctx.layer_id_at(*p).is_none_or(|l| !crate::ui::is_ui_layer(l))).and_then(|p| shown.iter().rposition(|f| f.2.iter().any(|t| inside(p, t))));
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("print_stand"))).with_clip_rect(vp);
    for (k, (_, _, tris, _)) in shown.iter().enumerate() {
        let colour = if Some(k) == hover { Color32::from_rgba_unmultiplied(255, 140, 30, 150) } else { Color32::from_rgba_unmultiplied(70, 150, 255, 110) };
        let mut mesh = egui::Mesh::default();
        for t in tris {
            let i = mesh.vertices.len() as u32;
            for p in t {
                mesh.colored_vertex(*p, colour);
            }
            mesh.add_triangle(i, i + 1, i + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// Picking, dragging and laying faces down with the mouse.
fn mouse(ctx: &egui::Context, vp: Rect, ws: &mut PrintWs, cad: &mut Cad, vi: &crate::view::ViewInfo) {
    let (pos, pressed, down, released, secondary, ctrl) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.secondary_clicked(), i.modifiers.command || i.modifiers.shift));
    if released || !down {
        // Moved onto another bed: that one is worked on.
        if ws.drag.as_ref().is_some_and(|d| d.moved) && let Some(k) = ws.selected.first().and_then(|id| ws.plate.item(*id)).and_then(|i| ws.bed_of(i)) {
            ws.plate.active = k;
        }
        ws.drag = None;
    }
    let Some(p) = pos else { return };
    let over_ui = ctx.layer_id_at(p).is_some_and(crate::ui::is_ui_layer);
    if !vp.contains(p) || over_ui || ws.job.is_some() || cad.prompt.is_some() || cad.notice.is_some() {
        if let Some(d) = ws.drag.as_mut() {
            d.moved |= false;
        }
        return;
    }
    let s = Vec2::new(p.x, p.y);
    if ws.lay_face {
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        if pressed {
            // A side shown, else the face clicked.
            let hit = stand_hit(ws, vi, s).or_else(|| super::pick(ws, vi, s).map(|(id, _, n)| (id, n)));
            if let Some((id, n)) = hit {
                ws.keep();
                ws.turn(id, mendy_document::print::lay_flat(n));
            }
            ws.lay_face = false;
        }
        return;
    }
    if pressed {
        ws.menu = None;
        match super::pick(ws, vi, s) {
            Some((id, at, _)) => {
                if ctrl {
                    if ws.selected.contains(&id) {
                        ws.selected.retain(|x| *x != id);
                    } else {
                        ws.selected.push(id);
                    }
                } else if !ws.selected.contains(&id) {
                    ws.selected = vec![id];
                }
                ws.version += 1;
                if ws.selected.contains(&id) {
                    ws.drag = Some(Drag { from: at, height: at.y, moved: false });
                }
            }
            None => {
                if !ctrl && !ws.selected.is_empty() {
                    ws.selected.clear();
                    ws.version += 1;
                }
                // A bed clicked: the one worked on.
                if let Some(k) = super::on_level(vi, s, 0.0).and_then(|q| ws.bed_at(q)) {
                    ws.plate.active = k;
                }
            }
        }
    }
    if down {
        if let Some(d) = ws.drag.clone() {
            if let Some(q) = super::on_level(vi, s, d.height) {
                let delta = DVec3::new(q.x - d.from.x, 0.0, q.z - d.from.z);
                if delta.length() > 1e-6 {
                    if !d.moved {
                        ws.keep();
                    }
                    let ids = ws.selected.clone();
                    for i in ws.plate.items.iter_mut().filter(|i| ids.contains(&i.id)) {
                        i.pose.t += delta;
                    }
                    ws.drag = Some(Drag { from: q, height: d.height, moved: true });
                    ws.touch();
                }
            }
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
    if secondary {
        let hit = super::pick(ws, vi, s).map(|h| h.0);
        if hit.is_none() && let Some(k) = super::on_level(vi, s, 0.0).and_then(|q| ws.bed_at(q)) {
            ws.plate.active = k;
        }
        if let Some(id) = hit {
            if !ws.selected.contains(&id) {
                ws.selected = vec![id];
                ws.version += 1;
            }
        }
        ws.menu = Some((p, hit));
    }
}

/// The right-click menu of the plate.
fn item_menu(ctx: &egui::Context, ws: &mut PrintWs) {
    let Some((at, hit)) = ws.menu else { return };
    let mut close = false;
    let r = egui::Area::new("print_menu".into()).fixed_pos(at).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(150.0);
            if hit.is_some() {
                let before = ws.plate.clone();
                let lay = ws.lay_face;
                item_actions(ui, ws);
                close = ws.plate != before || ws.lay_face != lay;
            } else {
                let several = ws.plate.bed_count() > 1;
                let k = ws.active();
                if crate::icons::menu_item(ui, if several { "Arrange this Bed" } else { "Arrange" }).clicked() {
                    ws.keep();
                    ws.arrange(None);
                    close = true;
                }
                if ws.is_tab() && crate::icons::menu_item(ui, "Add Bed").clicked() {
                    ws.add_bed();
                    close = true;
                }
                if several && crate::icons::menu_item(ui, &format!("Delete Bed {}", k + 1)).clicked() {
                    ws.delete_bed(k);
                    close = true;
                }
                if crate::icons::menu_item(ui, "Select All   Ctrl+A").clicked() {
                    ws.selected = ws.plate.items.iter().map(|i| i.id).collect();
                    ws.version += 1;
                    close = true;
                }
            }
        });
    });
    let clicked_away = ctx.input(|i| i.pointer.any_pressed()) && !ctx.pointer_latest_pos().is_some_and(|p| r.response.rect.contains(p));
    if close || clicked_away || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ws.menu = None;
    }
}

fn prepare_keys(ctx: &egui::Context, ws: &mut PrintWs) {
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    let (del, undo, redo, all, esc) = ctx.input(|i| {
        let c = i.modifiers.command;
        (i.key_pressed(egui::Key::Delete), c && i.key_pressed(egui::Key::Z), c && i.key_pressed(egui::Key::Y), c && i.key_pressed(egui::Key::A), i.key_pressed(egui::Key::Escape))
    });
    if del && !ws.selected.is_empty() {
        let ids = ws.selected.clone();
        ws.keep();
        ws.delete(&ids);
    }
    if undo {
        ws.undo(true);
    }
    if redo {
        ws.undo(false);
    }
    if all {
        ws.selected = ws.plate.items.iter().map(|i| i.id).collect();
        ws.version += 1;
    }
    // 1 to 9: the filament of the selected parts, as in OrcaSlicer.
    if ws.filament_count() > 1 && !ws.selected.is_empty() {
        const KEYS: [egui::Key; 9] = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9];
        if let Some(k) = ctx.input(|i| if i.modifiers.any() { None } else { KEYS.iter().position(|k| i.key_pressed(*k)) }) {
            let ids = ws.selected.clone();
            ws.set_filament(&ids, k);
        }
    }
    if esc {
        ws.lay_face = false;
        if !ws.selected.is_empty() {
            ws.selected.clear();
            ws.version += 1;
        }
    }
}

fn preview_keys(ctx: &egui::Context, ws: &mut PrintWs) -> bool {
    if ctx.egui_wants_keyboard_input() {
        return false;
    }
    let n = ws.sliced.as_ref().map_or(0, |s| s.path.layers.len());
    if n == 0 {
        return false;
    }
    let (up, down, left, right, shift) = ctx.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.modifiers.shift));
    if up || down {
        let step = |v: usize| if up { (v + 1).min(n - 1) } else { v.saturating_sub(1) };
        if shift {
            ws.layers.0 = step(ws.layers.0).min(ws.layers.1);
        } else {
            ws.layers.1 = step(ws.layers.1).max(ws.layers.0);
            ws.moves = usize::MAX;
        }
    }
    if left || right {
        let count = ws.layer_moves(ws.layers.1).len();
        let k = ws.moves.min(count);
        let k = if right { (k + 1).min(count) } else { k.saturating_sub(1) };
        ws.moves = if k >= count { usize::MAX } else { k };
    }
    true
}

/// The colors of the toolpaths and what the print takes.
fn legend(ctx: &egui::Context, vp: Rect, ws: &mut PrintWs) {
    let stale = ws.stale();
    egui::Area::new("print_legend".into()).fixed_pos(vp.min + vec2(10.0, 10.0)).order(egui::Order::Background).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_max_width(250.0);
            ui.horizontal(|ui| {
                ui.label("Color by");
                egui::ComboBox::from_id_salt("print_color_by").selected_text(ws.color_by.name()).show_ui(ui, |ui| {
                    for c in ColorBy::ALL {
                        ui.selectable_value(&mut ws.color_by, c, c.name());
                    }
                });
            });
            let Some(s) = ws.sliced.as_ref() else { return };
            let stats = s.stats.clone().unwrap_or_default();
            let features = s.features.clone();
            let range = s.ranges.get(ws.color_by.index()).copied().unwrap_or((0.0, 1.0));
            ui.add_space(4.0);
            if ws.color_by == ColorBy::Feature {
                let total: f64 = stats.features.iter().map(|f| f.1).sum::<f64>().max(1e-9);
                for f in features.iter().copied().filter(|f| *f != Feature::Travel) {
                    ui.horizontal(|ui| {
                        let mut shown = !ws.hidden.contains(&f);
                        if ui.checkbox(&mut shown, "").changed() {
                            if shown {
                                ws.hidden.remove(&f);
                            } else {
                                ws.hidden.insert(f);
                            }
                        }
                        let c = f.color();
                        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 2.0, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8));
                        ui.label(f.name());
                        let share = stats.features.iter().filter(|x| mendy_document::print::gcode::Feature::of(&x.0) == f).map(|x| x.1).sum::<f64>() / total;
                        if share > 0.0 {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(format!("{:.0}%", share * 100.0)).weak());
                            });
                        }
                    });
                }
            } else if ws.color_by == ColorBy::Filament {
                let names = ws.plate.filaments();
                for (k, c) in s.colours.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(18.0, 14.0), egui::Sense::hover());
                        ui.painter().rect(r, 2.0, rgb(*c), Stroke::new(1.0, Color32::from_rgb(120, 126, 138)), egui::StrokeKind::Inside);
                        number_on(ui.painter(), r, k, *c);
                        // The grams at the right first, the name cut to what is left.
                        let grams = stats.filaments.get(k).map(|(g, _)| format!("{g:.1} g")).unwrap_or_default();
                        let name = names.get(k).cloned().unwrap_or_default();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(grams).weak());
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.add(egui::Label::new(name.clone()).truncate()).on_hover_text(name);
                            });
                        });
                    });
                }
            } else {
                let (r, _) = ui.allocate_exact_size(vec2(220.0, 12.0), egui::Sense::hover());
                let n = 32;
                for k in 0..n {
                    let c = super::ramp(k as f32 / (n - 1) as f32);
                    let x0 = r.left() + r.width() * k as f32 / n as f32;
                    let x1 = r.left() + r.width() * (k + 1) as f32 / n as f32;
                    ui.painter().rect_filled(Rect::from_min_max(pos2(x0, r.top()), pos2(x1 + 0.5, r.bottom())), 0.0, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8));
                }
                ui.horizontal(|ui| {
                    let unit = ws.color_by.unit();
                    ui.label(format!("{} {unit}", num(range.0 as f64)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("{} {unit}", num(range.1 as f64)));
                    });
                });
            }
            ui.checkbox(&mut ws.travel, "Travel (top layer)");
            ui.separator();
            egui::Grid::new("print_stats").num_columns(2).spacing([14.0, 2.0]).show(ui, |ui| {
                ui.label("Time");
                ui.label(RichText::new(stats.time_text()).strong());
                ui.end_row();
                ui.label("Filament");
                ui.label(format!("{:.1} g, {:.2} m", stats.grams, stats.length / 1000.0));
                ui.end_row();
                if stats.changes > 0 {
                    ui.label("Color changes");
                    ui.label(format!("{}", stats.changes));
                    ui.end_row();
                }
                if stats.cost > 0.0 {
                    ui.label("Cost");
                    ui.label(format!("{:.2}", stats.cost));
                    ui.end_row();
                }
                ui.label("Layers");
                ui.label(format!("{}", s.path.layers.len()));
                ui.end_row();
            });
            if stale {
                ui.add_space(4.0);
                ui.label(RichText::new("The plate or settings changed since: slice again.").color(CHANGED));
            }
        });
    });
}

/// The layers shown: a slider with two handles at the right of the view.
/// The size of the nozzle, on a tag beside it, a line to its side.
fn nozzle_label(ctx: &egui::Context, vp: Rect, ws: &PrintWs, vi: &crate::view::ViewInfo) {
    let Some(tip) = ws.nozzle() else { return };
    let size = number_of(&ws.value("nozzle_diameter")).filter(|d| *d > 0.0).unwrap_or(0.4);
    let tip = super::bed_v(tip);
    let side = |dx: f32| {
        let q = vi.to_screen(tip + bevy::math::Vec3::new(dx, super::NOZZLE_SIDE[1], 0.0));
        pos2(q.x, q.y)
    };
    // The side of the hexagon that is to the right on the screen.
    let (a, b) = (side(super::NOZZLE_SIDE[0]), side(-super::NOZZLE_SIDE[0]));
    let from = if a.x >= b.x { a } else { b };
    if !vp.shrink(4.0).contains(from) {
        return;
    }
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("print_nozzle_tag"))).with_clip_rect(vp);
    let text = format!("Nozzle {} mm", (size * 100.0).round() / 100.0);
    let g = p.layout_no_wrap(text, egui::FontId::proportional(12.0), Color32::from_rgb(60, 38, 14));
    let at = from + vec2(34.0, -22.0);
    let tag = Rect::from_min_size(at, g.size() + vec2(12.0, 6.0));
    let ink = Color32::from_rgb(150, 98, 40);
    p.line_segment([from, pos2(tag.left(), tag.center().y)], Stroke::new(1.2, ink));
    p.circle_filled(from, 2.5, ink);
    p.rect(tag, 3.0, Color32::from_rgba_unmultiplied(250, 236, 214, 235), Stroke::new(1.0, ink), egui::StrokeKind::Inside);
    p.galley(at + vec2(6.0, 3.0), g, Color32::from_rgb(60, 38, 14));
}

fn layer_slider(ctx: &egui::Context, vp: Rect, ws: &mut PrintWs) {
    let Some(s) = ws.sliced.as_ref() else { return };
    let n = s.path.layers.len();
    if n == 0 {
        return;
    }
    let zs: Vec<f32> = s.path.layers.iter().map(|l| l.z).collect();
    let (tools, colours) = (s.tools.clone(), s.colours.clone());
    let r = Rect::from_min_max(pos2(vp.right() - 70.0, vp.top() + 40.0), pos2(vp.right() - 12.0, vp.bottom() - 70.0));
    if r.height() < 60.0 {
        return;
    }
    egui::Area::new("print_layers".into()).fixed_pos(r.min).order(egui::Order::Background).show(ctx, |ui| {
        let (rect, resp) = ui.allocate_exact_size(r.size(), egui::Sense::click_and_drag());
        let x = rect.right() - 14.0;
        let (top, bottom) = (rect.top() + 10.0, rect.bottom() - 10.0);
        let y_of = |l: usize| bottom - (bottom - top) * if n > 1 { l as f32 / (n - 1) as f32 } else { 1.0 };
        let l_of = |y: f32| (((bottom - y) / (bottom - top)).clamp(0.0, 1.0) * (n - 1) as f32).round() as usize;
        let p = ui.painter();
        let (lo, hi) = ws.layers;
        // Printed in more than one filament: the bar in the color of each
        // layer's filaments (side by side where a layer has several), a
        // mark where the color changes, dim outside the layers shown.
        let several = tools.iter().fold(0u32, |a, b| a | b).count_ones() > 1;
        if several && tools.len() == n {
            let colour = |f: u32| colours.get(f as usize).map_or(Color32::GRAY, |c| rgb(*c));
            let step = if n > 1 { (bottom - top) / (n - 1) as f32 } else { 0.0 };
            let mut l = 0;
            while l < n {
                let mut e = l;
                while e + 1 < n && tools[e + 1] == tools[l] {
                    e += 1;
                }
                let fs: Vec<u32> = (0..32).filter(|f| tools[l] & (1 << f) != 0).collect();
                let (y0, y1) = (y_of(e) - step / 2.0, y_of(l) + step / 2.0);
                let w = 6.0 / fs.len().max(1) as f32;
                for (k, f) in fs.iter().enumerate() {
                    let shown = e >= lo && l <= hi;
                    let c = colour(*f);
                    let c = if shown { c } else { c.gamma_multiply(0.35) };
                    p.rect_filled(Rect::from_min_max(pos2(x - 3.0 + w * k as f32, y0.max(top - 1.0)), pos2(x - 3.0 + w * (k + 1) as f32, y1.min(bottom + 1.0))), 0.0, c);
                }
                if l > 0 && tools[l] != 0 && tools[l - 1] != 0 {
                    let y = (y_of(l) + y_of(l - 1)) / 2.0;
                    p.line_segment([pos2(x - 8.0, y), pos2(x + 8.0, y)], Stroke::new(1.5, Color32::from_rgb(40, 44, 52)));
                    if resp.hover_pos().is_some_and(|q| (q.y - y).abs() < 4.0) {
                        let names = |b: u32| (0..32).filter(|f| b & (1 << f) != 0).map(|f| (f + 1).to_string()).collect::<Vec<_>>().join("+");
                        resp.clone().on_hover_text(format!("Layer {} ({:.2} mm): filament {} to {}", l + 1, zs.get(l).copied().unwrap_or(0.0), names(tools[l - 1]), names(tools[l])));
                    }
                }
                l = e + 1;
            }
        } else {
            p.line_segment([pos2(x, top), pos2(x, bottom)], Stroke::new(4.0, Color32::from_rgb(200, 203, 208)));
            p.line_segment([pos2(x, y_of(lo)), pos2(x, y_of(hi))], Stroke::new(4.0, ACCENT));
        }
        for (l, big) in [(lo, false), (hi, true)] {
            let y = y_of(l);
            p.circle(pos2(x, y), if big { 7.0 } else { 6.0 }, Color32::WHITE, Stroke::new(2.0, ACCENT));
            let text = format!("{}\n{:.2}", l + 1, zs.get(l).copied().unwrap_or(0.0));
            let g = p.layout(text, egui::FontId::proportional(11.0), Color32::from_rgb(40, 40, 40), 60.0);
            let at = pos2(x - 12.0 - g.size().x, y - g.size().y / 2.0);
            p.rect_filled(Rect::from_min_size(at - vec2(3.0, 1.0), g.size() + vec2(6.0, 2.0)), 3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 220));
            p.galley(at, g, Color32::BLACK);
        }
        let id = ui.id().with("which");
        if let Some(q) = resp.interact_pointer_pos() {
            let l = l_of(q.y);
            let which: bool = if resp.drag_started() || resp.clicked() {
                // The nearer handle; the top one when they meet.
                let w = (l as i64 - hi as i64).abs() <= (l as i64 - lo as i64).abs();
                ui.data_mut(|d| d.insert_temp(id, w));
                w
            } else {
                ui.data(|d| d.get_temp(id)).unwrap_or(true)
            };
            if which {
                ws.layers.1 = l.max(ws.layers.0);
                ws.moves = usize::MAX;
            } else {
                ws.layers.0 = l.min(ws.layers.1);
            }
        }
        if resp.hovered() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.5 {
                let h = ws.layers.1 as i64 + if wheel > 0.0 { 1 } else { -1 };
                ws.layers.1 = (h.clamp(0, n as i64 - 1) as usize).max(ws.layers.0);
                ws.moves = usize::MAX;
            }
        }
    });
}

/// The moves of the top layer shown: a slider under the view.
fn move_slider(ctx: &egui::Context, vp: Rect, ws: &mut PrintWs) {
    let count = ws.layer_moves(ws.layers.1).len();
    if count == 0 {
        return;
    }
    let w = (vp.width() - 260.0).clamp(200.0, 640.0);
    egui::Area::new("print_moves".into()).fixed_pos(pos2(vp.center().x - w / 2.0, vp.bottom() - 44.0)).order(egui::Order::Background).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut k = ws.moves.min(count);
                ui.spacing_mut().slider_width = w - 120.0;
                if ui.add(egui::Slider::new(&mut k, 0..=count).show_value(false)).changed() {
                    ws.moves = if k >= count { usize::MAX } else { k };
                }
                ui.label(RichText::new(format!("{k} / {count}")).monospace().size(11.0));
            });
        });
    });
}

/// The ⚙ window of a preset: all its settings, and saving it as one's own.
fn editor(ctx: &egui::Context, vp: Rect, ws: &mut PrintWs, cad: &mut Cad) {
    let Some(kind) = ws.editor else { return };
    // Esc closes it, as the other windows (not while typing in it).
    let mut open = !(ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.egui_wants_keyboard_input());
    let preset = ws.preset(kind).cloned();
    egui::Window::new(format!("{} settings", kind.title())).id(egui::Id::new("print_editor")).open(&mut open).default_width(460.0).default_pos(pos2(vp.right() - 480.0, vp.top() + 44.0)).constrain_to(vp).resizable(true).collapsible(false).show(ctx, |ui| {
        if let Some(p) = &preset {
            let from = match p.origin {
                Origin::Mendy => "carried by Mendy CAD",
                Origin::System => "from OrcaSlicer (maker's)",
                Origin::OrcaUser => "from OrcaSlicer (yours)",
                Origin::Own => "yours",
            };
            ui.label(RichText::new(format!("{}  ({from})", p.name)).strong());
        }
        let tabs: Vec<Tab> = match kind {
            Kind::Machine => vec![Tab::Printer],
            Kind::Filament => vec![Tab::Filament],
            Kind::Process => Tab::PROCESS.to_vec(),
        };
        if tabs.len() > 1 {
            tab_buttons(ui, &tabs, &mut ws.tab);
        }
        let tab = if tabs.contains(&ws.tab) { ws.tab } else { tabs[0] };
        egui::ScrollArea::vertical().id_salt("print_editor_scroll").max_height(440.0).show(ui, |ui| {
            tab_rows(ui, ws, tab, true, "editor");
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Save as");
            ui.add(egui::TextEdit::singleline(&mut ws.save_name).desired_width(200.0));
            let name = ws.save_name.trim().to_string();
            let taken = ws.lib.find(kind, &name).is_some_and(|p| p.origin != Origin::Own);
            let can = !name.is_empty() && !taken;
            let r = ui.add_enabled(can, egui::Button::new("Save")).on_hover_text("A preset of your own, with the changes in it");
            if taken {
                ui.label(RichText::new("That name is taken").color(WARN).size(11.0));
            }
            if r.clicked() {
                save_preset(ws, cad, kind, &name);
            }
        });
        if preset.as_ref().is_some_and(|p| p.origin == Origin::Own) && ui.button("Delete this preset").clicked() {
            let name = preset.as_ref().map(|p| p.name.clone()).unwrap_or_default();
            ws.lib.delete(kind, &name);
            let m = ws.preset(Kind::Machine).cloned();
            if let Some(p) = ws.lib.pick(kind, "", if kind == Kind::Machine { None } else { m.as_ref() }) {
                let n = p.name.clone();
                choose(ws, kind, &n);
            }
            cad.status = format!("Deleted the preset {name}.");
        }
    });
    if !open {
        ws.editor = None;
    }
}

fn save_preset(ws: &mut PrintWs, cad: &mut Cad, kind: Kind, name: &str) {
    let Some(dir) = slicer::own_presets() else {
        cad.status = "There is no folder for presets here.".into();
        return;
    };
    let Some(mut p) = ws.preset(kind).cloned() else { return };
    p.name = name.to_string();
    let changes: std::collections::BTreeMap<String, String> = ws.plate.changes.iter().filter(|(k, _)| settings::find(k).is_some_and(|s| s.kind == kind)).map(|(k, v)| (k.clone(), v.clone())).collect();
    match ws.lib.save(&dir, p, &changes) {
        Ok(()) => {
            ws.keep();
            ws.plate.changes.retain(|k, _| !changes.contains_key(k));
            match kind {
                Kind::Machine => ws.plate.printer = name.into(),
                Kind::Filament => ws.plate.filament = name.into(),
                Kind::Process => ws.plate.process = name.into(),
            }
            ws.touch();
            cad.status = format!("Saved the preset {name}.");
        }
        Err(e) => cad.status = format!("Cannot save the preset: {e}"),
    }
}

/// OrcaSlicer is not here: where to get it, and how to show it to us.
fn missing(ctx: &egui::Context, ws: &mut PrintWs) {
    if !ws.missing {
        return;
    }
    let mut close = false;
    egui::Window::new("OrcaSlicer is needed to slice").id(egui::Id::new("print_missing")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label("Slicing turns the plate into G-code for the printer. Mendy CAD uses OrcaSlicer for it: a free slicer (AGPL-3.0) that is installed on its own. Prepare, the settings and Export 3MF work without it.");
        ui.add_space(6.0);
        let steps = if cfg!(windows) {
            "1. Download the Windows installer (OrcaSlicer_Windows_Installer_....exe) and run it.\n2. Click Check Again."
        } else if cfg!(target_os = "macos") {
            "1. Download the macOS .dmg and drag OrcaSlicer to Applications.\n2. Click Check Again."
        } else {
            "1. Download the AppImage (OrcaSlicer_Linux_AppImage_....AppImage).\n2. Put it in ~/Applications (or leave it in Downloads) and allow it to run: right-click > Properties > Executable, or chmod +x.\n3. Click Check Again. The Flatpak from Flathub is found too."
        };
        ui.label(steps);
        ui.add_space(6.0);
        match slicer::found() {
            Found::Yes(s) => {
                ui.label(RichText::new(format!("Found {} ({}).", s.version, s.how)).color(ACCENT).strong());
            }
            Found::Looking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Looking...");
                });
            }
            Found::No => {
                ui.label(RichText::new("Not found yet.").color(WARN));
                not_it(ui);
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Download").on_hover_text(slicer::DOWNLOAD).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(slicer::DOWNLOAD));
            }
            if ui.button("Check Again").clicked() {
                slicer::look_again();
            }
            if ui.button("Browse...").on_hover_text("Choose the OrcaSlicer program (or AppImage) yourself").clicked() {
                if let Some(p) = browse() {
                    let mut c = slicer::chosen();
                    c.slicer = Some(p);
                    slicer::set_chosen(&c);
                    slicer::look_again();
                }
            }
            if ui.button("Close").clicked() {
                close = true;
            }
        });
    });
    if close || matches!(slicer::found(), Found::Yes(_)) && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ws.missing = false;
    }
}

/// Why the program the user chose was not taken.
fn not_it(ui: &mut egui::Ui) {
    let Some(p) = slicer::chosen().slicer else { return };
    let why = if cfg!(windows) {
        format!("{} is not OrcaSlicer. Choose orca-slicer.exe in the folder OrcaSlicer was installed in (as C:\\Program Files\\OrcaSlicer), next to OrcaSlicer.dll.", p.display())
    } else {
        format!("{} did not answer as OrcaSlicer. Choose the OrcaSlicer program or AppImage, and allow it to run.", p.display())
    };
    ui.label(RichText::new(why).size(11.0).color(WARN));
}

/// The slicer program, chosen by the user.
pub fn browse() -> Option<std::path::PathBuf> {
    #[cfg(all(windows, not(target_arch = "wasm32")))]
    return rfd::FileDialog::new().set_title("The OrcaSlicer program").add_filter("OrcaSlicer", &["exe"]).set_directory(std::env::var_os("ProgramFiles").unwrap_or_default()).pick_file();
    #[cfg(not(any(windows, target_arch = "wasm32")))]
    return rfd::FileDialog::new().set_title("The OrcaSlicer program").pick_file();
    #[cfg(target_arch = "wasm32")]
    None
}

/// While it slices: what it is doing, and Cancel.
fn progress(ctx: &egui::Context, ws: &mut PrintWs) {
    let Some(j) = &ws.job else { return };
    let mut cancel = false;
    egui::Window::new(j.what).id(egui::Id::new("print_progress")).collapsible(false).resizable(false).title_bar(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_min_width(300.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(j.what).strong());
        });
        ui.label(format!("{}...   {:.0} s", j.told(), j.since.elapsed().as_secs_f64()));
        ui.add_space(4.0);
        if ui.button("Cancel").clicked() {
            cancel = true;
        }
    });
    if cancel {
        j.cancel();
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(200));
}

/// Options ▸ 3D Printing: which slicer is used.
pub fn options_page(ui: &mut egui::Ui) {
    ui.label(RichText::new("Slicer").strong());
    match slicer::found() {
        Found::Yes(s) => {
            ui.label(format!("{} ({})", s.version, s.how));
            ui.label(RichText::new(s.program.display().to_string()).weak().size(11.0));
        }
        Found::Looking => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Looking for OrcaSlicer...");
            });
        }
        Found::No => {
            ui.label(RichText::new("OrcaSlicer was not found.").color(WARN));
            not_it(ui);
        }
    }
    let c = slicer::chosen();
    ui.horizontal(|ui| {
        ui.label("Program");
        let shown = c.slicer.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Found by itself".into());
        ui.label(RichText::new(shown).monospace().size(11.0));
    });
    ui.horizontal(|ui| {
        if ui.button("Browse...").clicked() {
            if let Some(p) = browse() {
                let mut c = slicer::chosen();
                c.slicer = Some(p);
                slicer::set_chosen(&c);
                slicer::look_again();
            }
        }
        if c.slicer.is_some() && ui.button("Find by itself").clicked() {
            let mut c = slicer::chosen();
            c.slicer = None;
            slicer::set_chosen(&c);
            slicer::look_again();
        }
        if ui.button("Check Again").clicked() {
            slicer::look_again();
        }
        if ui.button("Download OrcaSlicer").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(slicer::DOWNLOAD));
        }
    });
    ui.add_space(6.0);
    ui.label(RichText::new("OrcaSlicer (AGPL-3.0) is a program of its own; Mendy CAD runs it to slice, and reads its presets from its settings folder.").weak().size(11.5));
    let _ = Pos2::ZERO;
}

/// The icon of a Settings button: the kind's own picture with a cog.
fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::Machine => Icon::Badged(&Icon::Printer, Badge::Cog),
        Kind::Filament => Icon::Badged(&Icon::Filament, Badge::Cog),
        Kind::Process => Icon::Badged(&Icon::PrintSettings, Badge::Cog),
    }
}
