//! Hardware in the Design Library: standard screws, nuts,
//! washers, pins and bearings, of ISO, ANSI (inch and metric), AS, BSI, DIN,
//! GB, IS, JIS and KS. Dragged onto a hole of an
//! assembly, a piece is sized for it, put in and mated; Smart Fasteners fills
//! every hole; a piece put in can be changed (Edit Hardware). In a part, a
//! piece opens as a part of its own.

use bevy::math::{DVec3, Vec2};
use bevy_egui::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, pos2, vec2};
use mendy_document::hardware::{Category, Kind, Spec, Standard};

use crate::assembly::fasten::{self, Stack};
use crate::icons::Icon;
use crate::state::{Cad, Sel};

const ACCENT: Color32 = Color32::from_rgb(0, 102, 204);
const INK: Color32 = Color32::from_rgb(25, 28, 34);

/// Its place in the Design Library.
pub const HERE: &str = " hardware";

/// What the pane holds between frames.
pub struct State {
    /// The standard (ISO, ANSI Inch, DIN...); `standard_set` once chosen by hand.
    pub standard: Standard,
    pub standard_set: bool,
    /// The kind chosen in the list.
    pub kind: Kind,
    /// None: sized from the hole it is dropped on.
    pub size: Option<String>,
    pub length: Option<f64>,
    pub stack: Stack,
    /// Being dragged to the model.
    pub drag: Option<Kind>,
    /// Smart Fasteners: one kind for all, or by the hole.
    pub smart_kind: Option<Kind>,
    pub smart_stack: Stack,
    pub smart_open: bool,
    /// Edit Hardware: the component, and what it is to become.
    pub edit: Option<(u32, Spec)>,
    pub job: Option<Job>,
    /// Towards the eye, as the view is now.
    pub eye: DVec3,
}

impl Default for State {
    fn default() -> Self {
        State {
            standard: Standard::Iso,
            standard_set: false,
            kind: Kind::SocketHeadCapScrew,
            size: None,
            length: None,
            stack: Stack::alone(),
            drag: None,
            smart_kind: None,
            smart_stack: Stack { top_washer: Some(Kind::Washer), bottom_washer: Some(Kind::Washer), nut: Some(Kind::HexNut), standard: None },
            smart_open: false,
            edit: None,
            job: None,
            eye: DVec3::Z,
        }
    }
}

/// Work that needs the kernel, done when the model is next brought up to date.
pub enum Job {
    /// A piece dropped on a face: in the hole there, or else where it fell.
    Drop { kind: Kind, size: Option<String>, length: Option<f64>, stack: Stack, face: Option<usize>, at: DVec3, eye: DVec3 },
    Smart { kind: Option<Kind>, stack: Stack, comps: Vec<u32>, eye: DVec3 },
    Edit { comp: u32, spec: Spec },
}

/// Opens the Design Library at the hardware (or at its Smart Fasteners).
pub fn open(cad: &mut Cad, smart: bool) {
    // Inch hardware in an inch document, until chosen by hand.
    if !cad.hw.standard_set {
        let units = cad.asm.as_ref().map_or(cad.doc.units, |a| a.a.units);
        let inch = matches!(units.length, mendy_document::units::Length::Inch | mendy_document::units::Length::Foot);
        set_standard(cad, if inch { Standard::Ansi } else { Standard::Iso });
    }
    cad.hw.smart_open |= smart;
    crate::plugins::library::show(HERE);
}

fn set_standard(cad: &mut Cad, st: Standard) {
    if cad.hw.standard != st {
        cad.hw.size = None;
        cad.hw.length = None;
    }
    cad.hw.standard = st;
    // What the standard does not have, it does not offer.
    if !cad.hw.kind.made_in(st) {
        cad.hw.kind = Kind::ALL.into_iter().find(|k| k.made_in(st)).unwrap_or(Kind::SocketHeadCapScrew);
    }
    for stack in [&mut cad.hw.stack, &mut cad.hw.smart_stack] {
        stack.standard = Some(st);
        for k in [&mut stack.top_washer, &mut stack.bottom_washer, &mut stack.nut] {
            if k.is_some_and(|x| !x.made_in(st)) {
                *k = [Kind::Washer, Kind::HexNut].into_iter().find(|x| Some(x.category()) == k.map(|y| y.category()));
            }
        }
    }
    if cad.hw.smart_kind.is_some_and(|k| !k.made_in(st)) {
        cad.hw.smart_kind = None;
    }
}

/// A piece of the chosen kind, of the size and length chosen, or the usual one.
fn chosen(st: &State) -> Spec {
    let mut s = Spec::default_in(st.kind, st.standard);
    if let Some(size) = &st.size {
        s.size = size.clone();
        if st.kind.has_length() {
            let l = s.length;
            s.length = Spec::new(st.kind, size, 0.0).length_for(l, false).unwrap_or(l);
        }
    }
    if let Some(l) = st.length.filter(|_| st.kind.has_length()) {
        s.length = l;
    }
    s
}

/// Its part of the Design Library: the standards, the kinds to drag, and
/// what goes with the one chosen.
pub fn section(ui: &mut egui::Ui, cad: &mut Cad) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for st in Standard::ALL {
            if ui.selectable_label(cad.hw.standard == st, st.label()).on_hover_text(st.about()).clicked() {
                set_standard(cad, st);
                cad.hw.standard_set = true;
            }
        }
    });
    library(ui, cad);
    ui.add_space(6.0);
    options(ui, cad);
    if cad.in_assembly() {
        ui.add_space(4.0);
        smart_panel(ui, cad);
    }
    ui.add_space(4.0);
}

/// The kinds of the standard a search finds ("m8 hex", "bearing"), and the
/// size that was named in it.
fn hits(search: &str, st: Standard) -> Vec<(Kind, Option<String>)> {
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    let of = |k: Kind| {
        let text = format!("{} {} {}", k.label(), k.standard_in(st), k.category().label()).to_lowercase();
        let sizes = k.sizes_in(st);
        let mut size = None;
        for w in &words {
            if text.contains(w.as_str()) {
                continue;
            }
            size = Some(sizes.iter().find(|s| s.to_lowercase() == *w)?.to_string());
        }
        Some((k, size))
    };
    if words.is_empty() { vec![] } else { Kind::ALL.into_iter().filter(|k| k.made_in(st)).filter_map(of).collect() }
}

/// The hardware a search finds, and the options of the one chosen of it.
/// Whether there was any.
pub fn found(ui: &mut egui::Ui, cad: &mut Cad, search: &str) -> bool {
    let hits = hits(search, cad.hw.standard);
    for (kind, size) in &hits {
        row(ui, cad, *kind, size.as_deref());
    }
    if hits.iter().any(|h| h.0 == cad.hw.kind) {
        ui.add_space(4.0);
        options(ui, cad);
    }
    !hits.is_empty()
}

/// The kinds, by category, to choose and drag.
fn library(ui: &mut egui::Ui, cad: &mut Cad) {
    let st = cad.hw.standard;
    for cat in Category::ALL.into_iter().filter(|c| Kind::ALL.iter().any(|k| k.category() == *c && k.made_in(st))) {
        let id = ui.make_persistent_id(("hw_cat", cat.label()));
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, cat == Category::Screws)
            .show_header(ui, |ui| {
                ui.label(RichText::new(cat.label()).strong());
            })
            .body(|ui| {
                for kind in Kind::ALL.into_iter().filter(|k| k.category() == cat && k.made_in(st)) {
                    row(ui, cad, kind, None);
                }
            });
    }
}

/// A kind, to choose and drag; with the size a search named.
fn row(ui: &mut egui::Ui, cad: &mut Cad, kind: Kind, size: Option<&str>) {
    let on = cad.hw.kind == kind;
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click_and_drag());
    if on {
        ui.painter().rect_filled(r, 2.0, Color32::from_rgb(214, 230, 248));
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 2.0, Color32::from_rgb(232, 241, 251));
    }
    glyph(ui.painter(), Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(26.0, 26.0)), kind);
    let label = size.map_or(kind.label().to_string(), |s| format!("{} {s}", kind.label()));
    let text = ui.painter_at(r);
    text.text(pos2(r.left() + 40.0, r.center().y - 7.0), Align2::LEFT_CENTER, label, FontId::proportional(12.5), INK);
    text.text(pos2(r.left() + 40.0, r.center().y + 8.0), Align2::LEFT_CENTER, kind.standard_in(cad.hw.standard), FontId::proportional(10.5), Color32::from_rgb(110, 116, 128));
    let resp = resp.on_hover_text(if cad.in_assembly() { "Drag onto a hole: it is sized and mated. Drop it on a face or in open space to mate it yourself." } else { "Choose it, then Open as Part. Hardware is dragged into assemblies." });
    if resp.clicked() || resp.drag_started() {
        if cad.hw.kind != kind {
            cad.hw.kind = kind;
            cad.hw.size = None;
            cad.hw.length = None;
        }
        if let Some(s) = size {
            cad.hw.size = Some(s.to_string());
        }
    }
    if resp.drag_started() {
        cad.hw.drag = Some(kind);
    }
    if resp.double_clicked() && !cad.in_assembly() {
        open_as_part(cad);
    }
}

fn size_label(s: &Option<String>) -> String {
    s.clone().unwrap_or_else(|| "From the hole".into())
}

fn kind_choice(ui: &mut egui::Ui, id: &str, label: &str, v: &mut Option<Kind>, kinds: &[Kind], st: Standard) {
    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(id).selected_text(v.map_or("None", |k| k.label())).width(150.0).show_ui(ui, |ui| {
            ui.selectable_value(v, None, "None");
            for k in kinds.iter().filter(|k| k.made_in(st)) {
                ui.selectable_value(v, Some(*k), format!("{} ({})", k.label(), k.standard_in(st)));
            }
        });
    });
}

/// Size, length and what goes with it, for the kind chosen.
fn options(ui: &mut egui::Ui, cad: &mut Cad) {
    let kind = cad.hw.kind;
    crate::ui::group_opt(ui, kind.label(), |ui| {
        let auto = cad.in_assembly();
        egui::Grid::new("hw_opts").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label(if kind == Kind::BallBearing { "Bearing" } else { "Size" });
            let shown = if auto { size_label(&cad.hw.size) } else { chosen(&cad.hw).size };
            egui::ComboBox::from_id_salt("hw_size").selected_text(shown).width(130.0).show_ui(ui, |ui| {
                if auto {
                    ui.selectable_value(&mut cad.hw.size, None, "From the hole");
                }
                for s in kind.sizes_in(cad.hw.standard) {
                    ui.selectable_value(&mut cad.hw.size, Some(s.to_string()), s);
                }
            });
            ui.end_row();
            if kind.has_length() {
                ui.label("Length");
                let probe = Spec::new(kind, &chosen(&cad.hw).size, 0.0);
                let lengths = probe.lengths();
                let shown = if auto { cad.hw.length.map_or_else(|| "From the hole".into(), |l| probe.length_text(l)) } else { probe.length_text(chosen(&cad.hw).length) };
                egui::ComboBox::from_id_salt("hw_length").selected_text(shown).width(130.0).show_ui(ui, |ui| {
                    if auto {
                        ui.selectable_value(&mut cad.hw.length, None, "From the hole");
                    }
                    for l in lengths {
                        ui.selectable_value(&mut cad.hw.length, Some(l), probe.length_text(l));
                    }
                });
                ui.end_row();
            }
        });
        if kind.is_screw() && !kind.flush() && auto {
            let washers = [Kind::Washer, Kind::LargeWasher];
            let st = cad.hw.standard;
            kind_choice(ui, "hw_top", "Under the head", &mut cad.hw.stack.top_washer, &washers, st);
            kind_choice(ui, "hw_nut", "Nut (through)", &mut cad.hw.stack.nut, &[Kind::HexNut, Kind::LockNut], st);
            if cad.hw.stack.nut.is_some() {
                kind_choice(ui, "hw_bottom", "Under the nut", &mut cad.hw.stack.bottom_washer, &washers, st);
            }
        }
        if auto {
            ui.label(RichText::new("Drag it from the list onto a hole, or into open space.").weak().small());
        } else if ui.button("Open as Part").on_hover_text("A new part document with this piece, to save or use in assemblies.").clicked() {
            open_as_part(cad);
        }
    });
}

/// A new part of the piece chosen.
fn open_as_part(cad: &mut Cad) {
    let spec = chosen(&cad.hw);
    match spec.document() {
        Ok(mut doc) => {
            if !crate::commands::may_open(cad, crate::prompt::Next::NewPart) {
                return;
            }
            crate::commands::fresh_doc(cad);
            doc.units = crate::prefs::get().units;
            cad.doc = doc;
            cad.dirty_file = true;
            cad.needs_rebuild = true;
            cad.view_requests.push(crate::commands::ViewRequest::Std(crate::camera::StdView::Isometric));
            cad.set_status(format!("{}: a new part. Save it to keep it.", spec.name()));
        }
        Err(e) => cad.set_status(e),
    }
}

/// Edit Hardware: the selected piece, another size or length.
pub fn edit_panel(ui: &mut egui::Ui, cad: &mut Cad) {
    let one = match cad.selection.as_slice() {
        [Sel::Comp(c)] => Some(*c),
        [s] => cad.asm.as_ref().and_then(|a| a.comp_of(s)),
        _ => None,
    };
    let Some((comp, now)) = one.and_then(|c| fasten::spec_of(cad, c).map(|s| (c, s))) else {
        cad.hw.edit = None;
        return;
    };
    if cad.hw.edit.as_ref().is_none_or(|e| e.0 != comp) {
        cad.hw.edit = Some((comp, now.clone()));
    }
    let name = cad.asm.as_ref().map_or(String::new(), |a| a.a.comp_name(comp));
    let mut apply = false;
    crate::ui::group_opt(ui, "Edit Hardware", |ui| {
        ui.label(RichText::new(name).strong());
        let Some((_, spec)) = cad.hw.edit.as_mut() else { return };
        egui::Grid::new("hw_edit").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label("Size");
            egui::ComboBox::from_id_salt("hw_edit_size").selected_text(spec.size.clone()).width(130.0).show_ui(ui, |ui| {
                for s in spec.kind.sizes_in(spec.standard()) {
                    if ui.selectable_label(spec.size == s, s).clicked() {
                        spec.size = s.to_string();
                        if spec.kind.has_length() {
                            spec.length = spec.length_for(spec.length, false).unwrap_or(spec.length);
                        }
                    }
                }
            });
            ui.end_row();
            if spec.kind.has_length() {
                ui.label("Length");
                egui::ComboBox::from_id_salt("hw_edit_length").selected_text(spec.length_text(spec.length)).width(130.0).show_ui(ui, |ui| {
                    for l in spec.lengths() {
                        let text = spec.length_text(l);
                        ui.selectable_value(&mut spec.length, l, text);
                    }
                });
                ui.end_row();
            }
        });
        ui.add_enabled_ui(*spec != now, |ui| {
            if ui.button("Apply").on_hover_text("This component becomes the size chosen; its mates follow.").clicked() {
                apply = true;
            }
        });
    });
    if apply {
        if let Some((comp, spec)) = cad.hw.edit.clone() {
            cad.hw.job = Some(Job::Edit { comp, spec });
            cad.needs_rebuild = true;
        }
    }
    ui.add_space(6.0);
}

fn smart_panel(ui: &mut egui::Ui, cad: &mut Cad) {
    let id = ui.make_persistent_id("hw_smart");
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let asked = cad.hw.smart_open;
    if asked {
        state.set_open(true);
        cad.hw.smart_open = crate::plugins::library::coming();
    }
    let all = state
        .show_header(ui, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            crate::icons::paint(ui.painter(), r, Icon::Hole, true);
            ui.label(RichText::new("Smart Fasteners").strong());
        })
        .body(|ui| {
            ui.label(RichText::new("Puts screws in every free round hole: countersunk ones in countersinks, socket head cap screws in counterbores and blind holes, hex screws through plain holes; sized and mated.").weak().small());
            let screws: Vec<Kind> = Kind::ALL.into_iter().filter(|k| k.is_screw() && k.made_in(cad.hw.standard)).collect();
            ui.horizontal(|ui| {
                ui.label("Screw");
                egui::ComboBox::from_id_salt("hw_smart_kind").selected_text(cad.hw.smart_kind.map_or("By the hole", |k| k.label())).width(150.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut cad.hw.smart_kind, None, "By the hole");
                    for k in &screws {
                        ui.selectable_value(&mut cad.hw.smart_kind, Some(*k), format!("{} ({})", k.label(), k.standard_in(cad.hw.standard)));
                    }
                });
            });
            let washers = [Kind::Washer, Kind::LargeWasher];
            let st = cad.hw.standard;
            kind_choice(ui, "hw_smart_top", "Under the head", &mut cad.hw.smart_stack.top_washer, &washers, st);
            kind_choice(ui, "hw_smart_nut", "Nut (through)", &mut cad.hw.smart_stack.nut, &[Kind::HexNut, Kind::LockNut], st);
            if cad.hw.smart_stack.nut.is_some() {
                kind_choice(ui, "hw_smart_bottom", "Under the nut", &mut cad.hw.smart_stack.bottom_washer, &washers, st);
            }
            let comps: Vec<u32> = {
                let asm = cad.asm.as_ref();
                let mut v: Vec<u32> = cad.selection.iter().filter_map(|s| asm.and_then(|a| a.comp_of(s))).collect();
                v.dedup();
                v
            };
            let what = if comps.is_empty() { "Fill the holes of the assembly".to_string() } else { format!("Fill the holes of {} selected", comps.len()) };
            if ui.button(what).clicked() {
                cad.hw.job = Some(Job::Smart { kind: cad.hw.smart_kind, stack: cad.hw.smart_stack.clone(), comps, eye: cad.hw.eye });
                cad.needs_rebuild = true;
            }
        });
    if asked {
        all.1.response.scroll_to_me(Some(egui::Align::TOP));
    }
}

/// Follows a piece dragged from the pane; dropped on the model, it goes in.
pub fn drag_drop(ctx: &egui::Context, cad: &mut Cad, vi: &crate::view::ViewInfo) {
    if vi.viewport.width() > 1.0 {
        cad.hw.eye = -vi.ray(vi.viewport.center()).1.as_dvec3();
    }
    let Some(kind) = cad.hw.drag else { return };
    let p = ctx.pointer_latest_pos();
    let at = |p: egui::Pos2| Vec2::new(p.x, p.y);
    let inside = p.is_some_and(|p| vi.viewport.contains(at(p)));
    let hit = p.filter(|_| inside && cad.in_assembly()).and_then(|p| crate::view::pick_face(cad, vi, at(p)).map(|(f, t)| {
        let (o, d) = vi.ray(at(p));
        (f, (o + d * t).as_dvec3(), -d.as_dvec3())
    }));
    cad.hover = hit.map(|h| Sel::Face(h.0));
    // Off the model it goes into open space, on the plane through the
    // middle of the assembly that faces the screen, unmated.
    let open = p.filter(|_| inside && cad.in_assembly() && hit.is_none()).map(|p| {
        let (o, d) = vi.ray(at(p));
        let (o, d) = (o.as_dvec3(), d.as_dvec3());
        let mid = cad.out.bbox.map(|(lo, hi)| (lo + hi) * 0.5).unwrap_or(DVec3::ZERO);
        let t = if d.dot(d) > 0.0 { (mid - o).dot(d) / d.dot(d) } else { 0.0 };
        (o + d * t, -d)
    });
    if let Some(p) = p {
        egui::Area::new("hw_drag".into()).fixed_pos(p + vec2(12.0, 12.0)).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    glyph(ui.painter(), r, kind);
                    ui.label(kind.label());
                });
            });
        });
    }
    ctx.set_cursor_icon(if hit.is_some() || open.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::NoDrop });
    if ctx.input(|i| i.pointer.primary_down()) {
        return;
    }
    cad.hw.drag = None;
    cad.hover = None;
    if !inside {
        return;
    }
    if !cad.in_assembly() {
        cad.set_status("Hardware goes into assemblies. In a part, choose a piece and Open as Part.");
        return;
    }
    if cad.pm.is_some() || cad.asm.as_ref().is_some_and(|a| a.busy()) {
        cad.set_status("Finish the command first.");
        return;
    }
    let Some((face, at, eye)) = hit.map(|(f, a, e)| (Some(f), a, e)).or(open.map(|(a, e)| (None, a, e))) else {
        return;
    };
    cad.hw.job = Some(Job::Drop { kind, size: cad.hw.size.clone(), length: cad.hw.length, stack: cad.hw.stack.clone(), face, at, eye });
    cad.needs_rebuild = true;
}

/// Does the work waiting for the kernel.
pub fn run(cad: &mut Cad, kernel: &mut mendy_kernel::Kernel) {
    let Some(job) = cad.hw.job.take() else { return };
    if cad.needs_rebuild {
        crate::assembly::rebuild(cad, kernel);
    }
    match job {
        Job::Drop { kind, size, length, stack, face, at, eye } => {
            let bearing = kind == Kind::BallBearing;
            let made = match face.and_then(|face| fasten::hole_at(cad, face, at, eye, bearing)) {
                Some(h) => fasten::fits(&h, kind, &stack, length, None).and_then(|mut fits| {
                    if let Some(size) = &size {
                        for f in fits.iter_mut().filter(|f| f.spec.kind == kind) {
                            f.spec.size = size.clone();
                            if kind.has_length() && length.is_none() {
                                f.spec.length = f.spec.length_for(f.spec.length, false).unwrap_or(f.spec.length);
                            }
                        }
                    }
                    let names: Vec<String> = fits.iter().map(|f| f.spec.name()).collect();
                    fasten::put(cad, kernel, fits).map(|c| (c, names))
                }),
                // Not a hole: where it fell, standing on the face, or
                // upright in open space, to be mated later.
                None => {
                    let mut spec = Spec::default_in(kind, stack.standard.unwrap_or_default());
                    if let Some(s) = size {
                        spec.size = s;
                        if kind.has_length() {
                            spec.length = spec.length_for(spec.length, false).unwrap_or(spec.length);
                        }
                    }
                    if let Some(l) = length {
                        spec.length = l;
                    }
                    let up = match face.and_then(|i| cad.out.faces.get(i)) {
                        Some(f) if f.planar => f.normal,
                        Some(_) => eye,
                        None => DVec3::Y,
                    };
                    let fit = fasten::Fit { spec: spec.clone(), pose: mendy_document::assembly::Pose { t: at, q: bevy::math::DQuat::from_rotation_arc(DVec3::Z, up.normalize()) }, mates: vec![] };
                    fasten::put(cad, kernel, vec![fit]).map(|c| (c, vec![spec.name()]))
                }
            };
            match made {
                Ok((comps, names)) => {
                    cad.set_status(format!("Added {}.", names.join(", ")));
                    if let Some(c) = comps.iter().copied().find(|c| fasten::spec_of(cad, *c).is_some_and(|s| s.kind == kind)) {
                        cad.selection = vec![Sel::Comp(c)];
                    }
                }
                Err(e) => cad.set_status(e),
            }
        }
        Job::Smart { kind, stack, comps, eye } => match fasten::smart(cad, kernel, kind, &stack, &comps, eye) {
            Ok((n, skipped)) => {
                let more = if skipped.is_empty() { String::new() } else { format!(" Not filled: {}", skipped.join(" ")) };
                cad.set_status(format!("Smart Fasteners filled {n} hole{}.{more}", if n == 1 { "" } else { "s" }));
            }
            Err(e) => cad.set_status(e),
        },
        Job::Edit { comp, spec } => match fasten::change_spec(cad, kernel, comp, spec.clone()) {
            Ok(()) => {
                cad.set_status(format!("Now {}.", spec.name()));
                cad.selection = vec![Sel::Comp(comp)];
                cad.hw.edit = None;
            }
            Err(e) => cad.set_status(e),
        },
    }
}

/// A small picture of a kind of hardware.
pub fn glyph(p: &egui::Painter, r: Rect, kind: Kind) {
    let c = r.center();
    let s = r.width() / 26.0;
    let dark = Color32::from_rgb(55, 60, 70);
    let steel = Color32::from_rgb(196, 200, 208);
    let black = Color32::from_rgb(45, 46, 50);
    let line = Stroke::new(1.0 * s, dark);
    let hex = |center: egui::Pos2, rad: f32| (0..6).map(|i| center + egui::Vec2::angled(std::f32::consts::FRAC_PI_3 * i as f32 + std::f32::consts::FRAC_PI_6) * rad).collect::<Vec<_>>();
    match kind.category() {
        Category::Screws => {
            let body = if matches!(kind, Kind::HexBolt | Kind::HexScrew) { steel } else { black };
            // Shank, with thread lines.
            let shank = Rect::from_min_max(pos2(c.x - 2.5 * s, c.y - 4.0 * s), pos2(c.x + 2.5 * s, c.y + 12.0 * s));
            p.rect(shank, 0.0, body, line, egui::StrokeKind::Inside);
            for i in 0..5 {
                let y = c.y - 1.0 * s + i as f32 * 2.6 * s;
                p.line_segment([pos2(shank.left(), y), pos2(shank.right(), y - 1.2 * s)], Stroke::new(0.8 * s, if body == black { Color32::from_gray(120) } else { dark }));
            }
            match kind {
                Kind::SetScrew => {}
                Kind::CountersunkScrew => {
                    p.add(egui::Shape::convex_polygon(vec![pos2(c.x - 8.0 * s, c.y - 9.0 * s), pos2(c.x + 8.0 * s, c.y - 9.0 * s), pos2(c.x + 2.5 * s, c.y - 3.5 * s), pos2(c.x - 2.5 * s, c.y - 3.5 * s)], body, line));
                }
                Kind::ButtonHeadScrew => {
                    p.add(egui::Shape::convex_polygon((0..=12).map(|i| c + vec2(0.0, -4.0 * s) + egui::Vec2::angled(std::f32::consts::PI + std::f32::consts::PI * i as f32 / 12.0) * vec2(7.0 * s, 5.0 * s)).collect(), body, line));
                }
                Kind::HexBolt | Kind::HexScrew => {
                    p.rect(Rect::from_min_max(pos2(c.x - 7.0 * s, c.y - 10.0 * s), pos2(c.x + 7.0 * s, c.y - 4.0 * s)), 1.0, body, line, egui::StrokeKind::Inside);
                    p.line_segment([pos2(c.x - 2.3 * s, c.y - 10.0 * s), pos2(c.x - 2.3 * s, c.y - 4.0 * s)], line);
                    p.line_segment([pos2(c.x + 2.3 * s, c.y - 10.0 * s), pos2(c.x + 2.3 * s, c.y - 4.0 * s)], line);
                }
                _ => {
                    p.rect(Rect::from_min_max(pos2(c.x - 5.5 * s, c.y - 12.0 * s), pos2(c.x + 5.5 * s, c.y - 4.0 * s)), 1.5 * s, body, line, egui::StrokeKind::Inside);
                }
            }
        }
        Category::Nuts => {
            p.add(egui::Shape::convex_polygon(hex(c, 11.0 * s), steel, line));
            p.circle(c, 5.0 * s, Color32::from_rgb(250, 250, 252), line);
            if kind == Kind::LockNut {
                p.circle_stroke(c, 7.5 * s, Stroke::new(1.5 * s, Color32::from_rgb(70, 110, 190)));
            }
        }
        Category::Washers => {
            let outer = if kind == Kind::LargeWasher { 12.0 } else { 10.0 };
            p.circle(c, outer * s, steel, line);
            p.circle(c, 4.5 * s, Color32::from_rgb(250, 250, 252), line);
        }
        Category::Pins => {
            let r2 = Rect::from_center_size(c, vec2(6.0 * s, 22.0 * s));
            p.rect(r2, 3.0 * s, Color32::from_rgb(214, 218, 224), line, egui::StrokeKind::Inside);
        }
        Category::Bearings => {
            p.circle(c, 12.0 * s, steel, line);
            p.circle(c, 9.0 * s, Color32::from_rgb(90, 94, 102), line);
            p.circle(c, 6.0 * s, steel, line);
            p.circle(c, 3.5 * s, Color32::from_rgb(250, 250, 252), line);
        }
    }
    let _ = ACCENT;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_names_the_size() {
        let h = hits("M8 hex nut", Standard::Iso);
        assert!(h.contains(&(Kind::HexNut, Some("M8".into()))), "{h:?}");
        assert!(h.iter().all(|x| x.1.as_deref() == Some("M8")));
        assert!(hits("bearing", Standard::Iso).iter().any(|x| *x == (Kind::BallBearing, None)));
        assert!(hits("m8", Standard::Iso).iter().any(|x| x.0 == Kind::SocketHeadCapScrew));
        assert!(hits("propeller", Standard::Iso).is_empty());
    }
}
