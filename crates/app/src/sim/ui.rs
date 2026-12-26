//! The Simulation tab's buttons, the study tree and the panel of an entry.

use super::{Edit, Field, Found, Outcome, accept, faces_of, fresh, new_study, num, open_study, run, start, studies, studies_mut, study};
use crate::icons::{Badge, Icon, icon_button};
use crate::state::Cad;
use crate::ui::{combo, group_opt, num_field, pm_header, sel_box, tree_row};
use bevy_egui::egui::{self, Color32, Pos2, Rect, Stroke, pos2, vec2};
use mendy_document::simulation::{FINISHES, Fatigue, StudyKind, Touching, Toward, Way, What};

const GREEN: Color32 = Color32::from_rgb(0, 140, 60);
const PURPLE: Color32 = Color32::from_rgb(130, 40, 170);

pub fn fixtures() -> [(What, &'static str); 5] {
    [
        (What::Fixed, "Faces that cannot move at all: bolted, welded or glued to something stiff."),
        (What::Roller, "Flat faces that slide along themselves but cannot lift off."),
        (What::Hinge, "Round faces that can only turn about their axis."),
        (What::Cylinder([true, false, false]), "Round faces: choose what is held, away from the axis, around it or along it."),
        (What::Moved([Some(0.0), None, None]), "Faces held or moved by so much along X, Y or Z."),
    ]
}

pub fn loads() -> [(What, &'static str); 7] {
    [
        (What::Force { newtons: 100.0, toward: Toward::Normal, reverse: false, each: false }, "A push or pull on faces, in newtons. 1 kg weighs 9.81 N."),
        (What::Pressure { mpa: 1.0, reverse: false }, "So much on each square millimetre. 1 MPa is 10 bar or 145 psi."),
        (What::Torque { nm: 10.0, reverse: false }, "Twists round faces about their axis."),
        (What::Bearing { newtons: 100.0, toward: Toward::X, reverse: false }, "What a shaft or pin presses on one side of its hole."),
        (What::Gravity { times: 1.0, toward: Toward::Y, reverse: false }, "The weight of the model itself."),
        (What::Centrifugal { rpm: 1000.0 }, "The model turns about the axis of a round face."),
        (What::Heated { celsius: 100.0 }, "The whole model at another temperature than the 20 °C it was made at."),
    ]
}

pub fn thermals() -> [(What, &'static str); 5] {
    [
        (What::Temperature { celsius: 100.0 }, "Faces that stay at a temperature."),
        (What::HeatPower { watts: 10.0 }, "Heat that goes in through faces, in watts."),
        (What::HeatFlux { w_m2: 1000.0 }, "Heat that goes in through each square metre."),
        (What::Convection { w_m2k: 10.0, air: 25.0 }, "Air or water that cools faces. Still air takes about 5 to 10 W/m²K, a fan 25 to 100, water 500 and more."),
        (What::Radiation { emissivity: 0.8, around: 25.0 }, "Faces that shine their heat away. Painted 0.9, bare metal 0.1 to 0.3."),
    ]
}

pub fn joints() -> [(What, &'static str); 1] {
    [(What::Bolt { diameter: 8.0, newtons: super::tight(8.0) }, "Two holes on one axis, tightened by a bolt: with a nut, or in a thread. The bolt itself need not be there.")]
}

/// Its picture, 20 by 20: green for what holds, purple for what pushes.
fn sign(p: &egui::Painter, r: Rect, w: Option<&What>, holds: bool) {
    let c = if holds { GREEN } else if w.is_some_and(|w| w.thermal()) { Color32::from_rgb(215, 60, 20) } else { PURPLE };
    let at = |x: f32, y: f32| pos2(r.left() + r.width() * x, r.top() + r.height() * y);
    let s = Stroke::new((r.width() / 11.0).max(1.4), c);
    let arrow = |a: Pos2, b: Pos2| {
        let u = (b - a).normalized();
        let n = vec2(-u.y, u.x);
        let k = r.width() * 0.13;
        p.line_segment([a, b - u * k], s);
        p.add(egui::Shape::convex_polygon(vec![b, b - u * k * 2.0 + n * k, b - u * k * 2.0 - n * k], c, Stroke::NONE));
    };
    let grey = Color32::from_rgb(175, 182, 192);
    p.rect_filled(Rect::from_min_max(at(0.1, 0.72), at(0.9, 0.95)), 1.0, grey);
    match w {
        None | Some(What::Fixed) if holds => {
            arrow(at(0.5, 0.05), at(0.5, 0.7));
            arrow(at(0.05, 0.45), at(0.42, 0.66));
            arrow(at(0.95, 0.45), at(0.58, 0.66));
        }
        Some(What::Roller) => [0.25, 0.5, 0.75].into_iter().for_each(|x| { p.circle_stroke(at(x, 0.58), r.width() * 0.11, s); }),
        Some(What::Hinge | What::Cylinder(_)) => {
            p.circle_stroke(at(0.5, 0.4), r.width() * 0.2, s);
            p.line_segment([at(0.36, 0.55), at(0.25, 0.72)], s);
            p.line_segment([at(0.64, 0.55), at(0.75, 0.72)], s);
        }
        Some(What::Bolt { .. }) => {
            let c = Color32::from_rgb(70, 90, 120);
            p.rect_filled(Rect::from_min_max(at(0.41, 0.2), at(0.59, 0.98)), 0.0, c);
            p.rect_filled(Rect::from_min_max(at(0.22, 0.1), at(0.78, 0.34)), 1.5, c);
        }
        Some(What::Pressure { .. }) => [0.2, 0.5, 0.8].into_iter().for_each(|x| arrow(at(x, 0.15), at(x, 0.7))),
        Some(What::Torque { .. } | What::Centrifugal { .. }) => {
            let round: Vec<Pos2> = (0..=10).map(|i| { let a = (200.0 - i as f32 * 22.0f32).to_radians(); at(0.5 + 0.32 * a.cos(), 0.42 - 0.3 * a.sin()) }).collect();
            let (a, b) = (round[9], round[10]);
            p.add(egui::Shape::line(round, s));
            arrow(a, b + (b - a) * 0.9);
        }
        Some(What::Convection { .. } | What::HeatFlux { .. } | What::HeatPower { .. } | What::Radiation { .. }) => for x in [0.25, 0.5, 0.75] {
            p.add(egui::Shape::line((0..=8).map(|i| at(x + 0.06 * (i as f32 * 1.6).sin(), 0.68 - i as f32 * 0.075)).collect(), s));
        },
        Some(What::Temperature { .. } | What::Heated { .. }) => {
            p.line_segment([at(0.5, 0.08), at(0.5, 0.5)], Stroke::new(r.width() * 0.16, c));
            p.circle_filled(at(0.5, 0.55), r.width() * 0.16, c);
        }
        _ => arrow(at(0.5, 0.05), at(0.5, 0.7)),
    }
}

/// A ribbon button with its own picture and, for more than one thing, a
/// menu.
fn button(ui: &mut egui::Ui, label: &str, enabled: bool, tip: &str, big: f32, draw: impl FnOnce(&egui::Painter, Rect)) -> egui::Response {
    let r = icon_button(ui, Icon::Blank, big, Some(label), false, enabled, tip);
    let c = pos2(r.rect.center().x, r.rect.top() + 3.0 + big / 2.0);
    draw(ui.painter(), Rect::from_center_size(c, egui::Vec2::splat(big * 0.86)));
    r
}

pub fn ribbon(ui: &mut egui::Ui, cad: &mut Cad, big: f32) {
    let free = cad.pm.is_none() && cad.sketch.is_none() && cad.sim.edit.is_none() && !cad.sim.busy();
    let kind = study(cad).map(|s| s.kind);
    let r = icon_button(ui, Icon::Badged(&Icon::Part, Badge::Plus), big, Some("New\nStudy"), false, free, "Starts a study: what it bears, how it rings, when it buckles, how warm it gets, what a fall does to it, how air goes past, or how it can be lighter.");
    if free {
        egui::Popup::menu(&r).show(|ui| {
            for (k, tip) in [
                (StudyKind::Static, "Stress, displacement and factor of safety under loads that stay."),
                (StudyKind::Frequency, "The speeds at which it rings, to keep motors away from them."),
                (StudyKind::Buckling, "How much a slender part takes before it gives way sideways."),
                (StudyKind::Thermal, "Temperatures once they have settled."),
                (StudyKind::Drop, "What it bears when it falls on a hard floor."),
                (StudyKind::Airflow, "A wind tunnel: how hard air or water pushes, and where it goes."),
                (StudyKind::Topology, "How it can be made lighter: what material the loads do not need."),
            ] {
                if ui.button(k.name()).on_hover_text(tip).clicked() {
                    new_study(cad, k);
                    ui.close();
                }
            }
        });
    }
    let part = !cad.in_assembly();
    let r = icon_button(ui, Icon::Material, big, Some("Apply\nMaterial"), false, free && part, "What the part is made of: its stiffness and strength.");
    if free && part {
        egui::Popup::menu(&r).show(|ui| crate::evaluate::material_menu(ui, cad));
    }
    ui.separator();
    let menu = |ui: &mut egui::Ui, cad: &mut Cad, label: &str, holds: bool, on: bool, tip: &str, list: &[(What, &str)]| {
        let first = list[0].0;
        let r = button(ui, label, free && on, tip, big, |p, r| sign(p, r, Some(&first), holds));
        if free && on {
            egui::Popup::menu(&r).show(|ui| {
                for (w, tip) in list {
                    if menu_row(ui, w).on_hover_text(*tip).clicked() {
                        start(cad, *w);
                        ui.close();
                    }
                }
            });
        }
    };
    let heat = kind == Some(StudyKind::Thermal);
    let alone = matches!(kind, Some(StudyKind::Drop | StudyKind::Airflow));
    menu(ui, cad, "Fixtures", true, kind.is_some() && !heat && !alone, "Where the part is held.", &fixtures());
    if heat {
        menu(ui, cad, "Thermal\nLoads", false, true, "Where heat goes in and out.", &thermals());
    } else {
        menu(ui, cad, "External\nLoads", false, matches!(kind, Some(StudyKind::Static | StudyKind::Buckling | StudyKind::Topology)), "What pushes, pulls and twists the part.", &loads());
    }
    if !heat && cad.out.bodies.len() > 1 {
        menu(ui, cad, "Bolt", false, kind == Some(StudyKind::Static), "Holds bodies together. How they touch is set in the study tree, under Connections.", &joints());
    }
    ui.separator();
    if icon_button(ui, Icon::Elements, big, Some("Mesh"), cad.sim.mesh_dialog, free && kind.is_some(), "How finely the part is divided, and the mesh itself.").clicked() {
        cad.sim.mesh_dialog = !cad.sim.mesh_dialog;
    }
    if button(ui, "Run This\nStudy", free && kind.is_some(), "Meshes the part if needed, and solves the study.", big, |p, r| {
        let g = if free && kind.is_some() { Color32::from_rgb(30, 150, 60) } else { Color32::from_rgb(180, 185, 190) };
        p.add(egui::Shape::convex_polygon(vec![r.left_top() + vec2(4.0, 2.0), pos2(r.right() - 2.0, r.center().y), r.left_bottom() + vec2(4.0, -2.0)], g, Stroke::NONE));
    }).clicked() {
        run(cad, false);
    }
    ui.separator();
    let list = cad.sim.outcome.as_ref().map_or(vec![], |o| plots(o));
    let on = !list.is_empty() && !cad.sim.busy();
    let r = icon_button(ui, Icon::Plot, big, Some("Results"), cad.sim.showing(), on, "The plots of the last run.");
    if on {
        egui::Popup::menu(&r).show(|ui| {
            for f in list {
                if ui.selectable_label(cad.sim.field == Some(f), f.name()).clicked() {
                    cad.sim.show(f);
                    ui.close();
                }
            }
        });
    }
    if icon_button(ui, Icon::Badged(&Icon::Part, Badge::Eye), big, Some("Show\nModel"), false, cad.sim.showing(), "Puts the results away and shows the model again.").clicked() {
        cad.sim.hide();
    }
}

fn menu_row(ui: &mut egui::Ui, w: &What) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(190.0, 24.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 2.0, Color32::from_rgb(229, 241, 251));
    }
    sign(ui.painter(), Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), vec2(17.0, 17.0)), Some(w), w.holds());
    ui.painter().text(pos2(r.left() + 30.0, r.center().y), egui::Align2::LEFT_CENTER, w.name(), egui::FontId::proportional(13.0), Color32::from_rgb(20, 20, 20));
    resp
}

/// The plots there are of what was found.
pub fn plots(o: &Outcome) -> Vec<Field> {
    let mut v = match &o.found {
        Found::Mesh => vec![],
        Found::Static(_) => vec![Field::Mises, Field::First, Field::Third, Field::Moved, Field::MovedX, Field::MovedY, Field::MovedZ, Field::Safety, Field::Life].into_iter().filter(|f| *f != Field::Life || o.study.fatigue.is_some()).collect(),
        Found::Modes(_) => vec![Field::Mode],
        Found::Drop(..) => vec![Field::Peak, Field::Mises, Field::First, Field::Third, Field::Moved],
        Found::Air(..) => return vec![Field::Press, Field::Wind],
        Found::Light(..) => vec![Field::Shape, Field::Mises, Field::Safety],
        Found::Warm(_) => vec![Field::Warm, Field::Flow],
    };
    v.push(Field::Mesh);
    v
}

/// The study tree, below the features.
pub fn tree(ui: &mut egui::Ui, cad: &mut Cad) {
    ui.spacing_mut().item_spacing.y = 1.0;
    let Some(open) = cad.sim.open.filter(|i| *i < studies(cad).len()) else {
        ui.add_space(8.0);
        if studies(cad).is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(8.0);
                ui.label(egui::RichText::new("No study yet. Choose New Study in the Simulation tab.").weak());
            });
        }
        for i in 0..studies(cad).len() {
            if tree_row(ui, Icon::Plot, &studies(cad)[i].name.clone(), 4.0, false, false, false, false).clicked() {
                open_study(cad, Some(i));
            }
        }
        return;
    };
    let s = studies(cad)[open].clone();
    let busy = cad.sim.busy() || cad.sim.edit.is_some();
    // Its name, and the others.
    if let Some(mut n) = cad.sim.naming.take() {
        let r = ui.add(egui::TextEdit::singleline(&mut n).desired_width(f32::INFINITY));
        r.request_focus();
        let (enter, esc) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if enter || r.clicked_elsewhere() {
            let n = n.trim().to_string();
            if !n.is_empty() && n != s.name && !studies(cad).iter().any(|s| s.name == n) {
                cad.checkpoint();
                studies_mut(cad)[open].name = n;
            }
        } else if !esc {
            cad.sim.naming = Some(n);
        }
    } else {
        let r = tree_row(ui, Icon::Plot, &format!("{}  ({})", s.name, s.kind.name()), 0.0, true, false, false, false);
        crate::ui::triangle(ui.painter(), pos2(r.rect.right() - 12.0, r.rect.center().y), true);
        egui::Popup::menu(&r).show(|ui| {
            for i in 0..studies(cad).len() {
                if ui.selectable_label(i == open, studies(cad)[i].name.clone()).clicked() {
                    open_study(cad, Some(i));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Rename Study").clicked() {
                cad.sim.naming = Some(s.name.clone());
                ui.close();
            }
            if ui.button("Copy Study").clicked() {
                cad.checkpoint();
                let mut c = s.clone();
                c.name = (1..).map(|n| if n == 1 { format!("Copy of {}", s.name) } else { format!("Copy of {} ({n})", s.name) }).find(|n| !studies(cad).iter().any(|s| s.name == *n)).unwrap();
                studies_mut(cad).push(c);
                let last = studies(cad).len() - 1;
                open_study(cad, Some(last));
                ui.close();
            }
            if ui.button("Delete Study").clicked() {
                cad.checkpoint();
                studies_mut(cad).remove(open);
                open_study(cad, None);
                ui.close();
            }
            if ui.button("Close Study").clicked() {
                open_study(cad, None);
                ui.close();
            }
        });
    }
    if cad.sim.open != Some(open) || studies(cad).len() <= open {
        return;
    }
    let air = s.kind == StudyKind::Airflow;
    if air {
        // (The wind asks for no material.)
    } else if cad.in_assembly() {
        tree_row(ui, Icon::Material, "Materials: of each part", 14.0, false, false, false, false);
    } else {
        let m = cad.doc.material.clone();
        let r = tree_row(ui, Icon::Material, &format!("Material: {}", m.as_deref().unwrap_or("not specified")), 14.0, false, false, m.is_none(), false);
        egui::Popup::menu(&r).show(|ui| crate::evaluate::material_menu(ui, cad));
    }
    if cad.out.bodies.len() > 1 && !air {
        let text = match s.touching {
            Touching::Bonded => "Connections: Bonded".to_string(),
            Touching::Free => "Connections: Free".into(),
            Touching::Contact => format!("Connections: Contact, friction {}", num(s.friction)),
        };
        let r = tree_row(ui, Icon::Combine, &text, 14.0, false, false, false, false);
        egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            for (t, n, tip) in [(Touching::Bonded, "Bonded", "Bodies that touch act as one, as if welded."), (Touching::Contact, "Contact", "Bodies press on each other, rub, and can come apart. Slower: it is solved in rounds."), (Touching::Free, "Free", "Bodies do not feel each other: each must be held by itself.")] {
                if ui.radio(s.touching == t, n).on_hover_text(tip).clicked() && s.touching != t {
                    cad.checkpoint();
                    studies_mut(cad)[open].touching = t;
                }
            }
            if s.touching == Touching::Contact {
                let mut f = s.friction;
                if num_field(ui, "Friction", &mut f, 0.01, 0.0..=2.0, "") && f != s.friction {
                    cad.checkpoint();
                    studies_mut(cad)[open].friction = f;
                }
                ui.label(egui::RichText::new("Dry steel 0.15 to 0.2, oiled 0.1, rubber 0.8").weak().size(11.5));
            }
        });
    }
    settings(ui, cad, open);
    let heat = s.kind == StudyKind::Thermal;
    let light = s.kind == StudyKind::Topology;
    let mut act: Option<(usize, u8)> = None;
    let bodies = cad.out.bodies.len();
    let bolt = if light { What::Kept } else { joints()[0].0 };
    for (holds, joins, title) in [(true, false, "Fixtures"), (false, false, if heat { "Thermal Loads" } else { "External Loads" }), (false, true, if light { "Kept Faces" } else { "Bolts" })] {
        if matches!(s.kind, StudyKind::Drop | StudyKind::Airflow) {
            break;
        }
        if (holds || joins) && heat || !holds && !joins && s.kind == StudyKind::Frequency || joins && !light && (s.kind != StudyKind::Static || bodies < 2) {
            continue;
        }
        let r = tree_row(ui, Icon::Blank, title, 14.0, false, false, false, false);
        sign(ui.painter(), Rect::from_min_size(r.rect.min + vec2(20.0, 2.0), vec2(16.0, 16.0)), joins.then_some(&bolt), holds);
        if !busy {
            egui::Popup::menu(&r).show(|ui| {
                let list: Vec<(What, &str)> = if holds { fixtures().to_vec() } else if joins && light { vec![(What::Kept, "Faces that stay as they are, besides those held and pushed.")] } else if joins { joints().to_vec() } else if heat { thermals().to_vec() } else { loads().to_vec() };
                for (w, tip) in list {
                    if menu_row(ui, &w).on_hover_text(tip).clicked() {
                        start(cad, w);
                        ui.close();
                    }
                }
            });
        }
        for (k, i) in s.items.iter().enumerate().filter(|(_, i)| i.what.holds() == holds && (i.what.joins() && !light || i.what.keeps() && light) == joins && (joins || !i.what.joins() && !i.what.keeps())) {
            let size = i.what.size();
            let bad = !i.what.everywhere() && !i.suppressed && faces_of(cad, i).len() < i.faces.len().max(1);
            let text = if size.is_empty() { i.name.clone() } else { format!("{}  ({size})", i.name) };
            let r = tree_row(ui, Icon::Blank, &text, 28.0, false, false, i.suppressed, bad);
            sign(ui.painter(), Rect::from_min_size(r.rect.min + vec2(34.0, 2.0), vec2(16.0, 16.0)), Some(&i.what), holds);
            if r.double_clicked() && !busy {
                act = Some((k, 0));
            }
            r.context_menu(|ui| {
                for (n, name) in ["Edit Definition...", if i.suppressed { "Unsuppress" } else { "Suppress" }, "Delete"].into_iter().enumerate() {
                    if ui.add_enabled(!busy, egui::Button::new(name)).clicked() {
                        act = Some((k, n as u8));
                        ui.close();
                    }
                }
            });
        }
    }
    match act {
        Some((k, 0)) => {
            cad.sim.hide();
            cad.selection.clear();
            cad.sim.edit = Some(Edit { item: s.items[k].clone(), which: Some(k), error: None });
        }
        Some((k, 1)) => {
            cad.checkpoint();
            let i = &mut studies_mut(cad)[open].items[k];
            i.suppressed = !i.suppressed;
        }
        Some((k, _)) => {
            cad.checkpoint();
            studies_mut(cad)[open].items.remove(k);
        }
        None => {}
    }
    if s.kind == StudyKind::Static {
        let text = match s.fatigue {
            None => "Fatigue: not studied".to_string(),
            Some(f) => format!("Fatigue: {}, {}", if f.reversed { "to and fro" } else { "on and off" }, FINISHES[f.finish.min(4)].0.to_lowercase()),
        };
        let r = tree_row(ui, Icon::Rebuild, &text, 14.0, false, false, s.fatigue.is_none(), false);
        egui::Popup::menu(&r).show(|ui| {
            let mut to = s.fatigue;
            for (f, n, tip) in [(None, "Loads that stay", "They are put on once."), (Some(false), "Loads that come and go", "From nothing to the loads and back, again and again."), (Some(true), "Loads to and fro", "As much the other way: a shaft that turns, something that shakes.")] {
                if ui.radio(s.fatigue.map(|x| x.reversed) == f, n).on_hover_text(tip).clicked() {
                    to = f.map(|reversed| Fatigue { reversed, finish: s.fatigue.map_or(2, |x| x.finish) });
                }
            }
            if let Some(f) = to {
                ui.separator();
                ui.label("Surface");
                for (i, (n, _)) in FINISHES.iter().enumerate() {
                    if ui.radio(f.finish == i, *n).clicked() {
                        to = Some(Fatigue { finish: i, ..f });
                    }
                }
            }
            if to != s.fatigue {
                cad.checkpoint();
                studies_mut(cad)[open].fatigue = to;
            }
        });
    }
    let how = s.size.map_or(if s.fine == 1.0 { "usual".to_string() } else { format!("{} times as fine", num(s.fine)) }, |x| format!("{} mm", num(x)));
    if tree_row(ui, Icon::Elements, &format!("{}: {how}", if air { "Cells of the air" } else { "Mesh" }), 14.0, cad.sim.mesh_dialog, false, false, false).clicked() {
        cad.sim.mesh_dialog = !cad.sim.mesh_dialog;
    }
    if cad.sim.mesh_dialog {
        mesh_settings(ui, cad, open);
    }
    if let Some(e) = cad.sim.error.clone() {
        egui::Frame::new().fill(Color32::from_rgb(253, 236, 234)).inner_margin(6.0).outer_margin(6.0).show(ui, |ui| ui.colored_label(Color32::from_rgb(170, 20, 20), e));
    }
    if let Some((what, part)) = cad.sim.progress() {
        ui.add_space(6.0);
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.label(what);
            ui.add(egui::ProgressBar::new(part.clamp(0.0, 1.0)).desired_height(8.0));
            if ui.button("Cancel").clicked() {
                cad.sim.stop();
            }
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
        return;
    }
    results(ui, cad);
}

/// Which of the six ways.
fn six(ui: &mut egui::Ui, label: &str, w: &mut Way) {
    ui.horizontal(|ui| {
        ui.label(label);
        combo(ui, label, super::more::words(*w), |ui| {
            for toward in [Toward::X, Toward::Y, Toward::Z] {
                for reverse in [false, true] {
                    let x = Way { toward, reverse };
                    ui.selectable_value(w, x, super::more::words(x));
                }
            }
        });
    });
}

/// What a drop test, the wind or a lighter part is asked with.
fn settings(ui: &mut egui::Ui, cad: &mut Cad, open: usize) {
    let s = &studies(cad)[open];
    if !matches!(s.kind, StudyKind::Drop | StudyKind::Airflow | StudyKind::Topology) {
        return;
    }
    let mut n = s.clone();
    egui::Frame::new().inner_margin(egui::Margin::symmetric(18, 4)).show(ui, |ui| match n.kind {
        StudyKind::Drop => {
            let d = &mut n.drop;
            ui.horizontal(|ui| {
                ui.radio_value(&mut d.by_speed, false, "Drop height");
                ui.radio_value(&mut d.by_speed, true, "Speed at impact");
            });
            if d.by_speed {
                num_field(ui, "Speed", &mut d.speed, 0.1, 0.01..=300.0, "m/s");
            } else {
                num_field(ui, "Height", &mut d.height, 10.0, 1.0..=1e6, "mm");
            }
            six(ui, "Falls to", &mut d.way);
        }
        StudyKind::Airflow => {
            let w = &mut n.air;
            ui.horizontal(|ui| {
                ui.radio_value(&mut w.water, false, "Air");
                ui.radio_value(&mut w.water, true, "Water");
            });
            num_field(ui, "Speed", &mut w.speed, 0.5, 0.01..=100.0, "m/s");
            ui.label(egui::RichText::new(format!("{} km/h", num(w.speed * 3.6))).weak().size(11.5));
            six(ui, "Blows to", &mut w.way);
        }
        _ => {
            let g = &mut n.lighter;
            let mut k = g.keep * 100.0;
            num_field(ui, "Material to keep", &mut k, 5.0, 5.0..=95.0, "%");
            g.keep = k / 100.0;
            num_field(ui, "Thinnest wall", &mut g.thick, 0.5, 0.0..=1e4, "mm");
            ui.horizontal(|ui| {
                ui.label("Alike across");
                for (i, x) in ["X", "Y", "Z"].into_iter().enumerate() {
                    ui.checkbox(&mut g.alike[i], x);
                }
            });
        }
    });
    if n != studies(cad)[open] {
        // (One step back for a whole drag.)
        let id = egui::Id::new("sim_settings");
        if !ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
            cad.checkpoint();
        }
        ui.data_mut(|d| d.insert_temp(id, true));
        studies_mut(cad)[open] = n;
    } else if !ui.input(|i| i.pointer.primary_down()) {
        ui.data_mut(|d| d.insert_temp(egui::Id::new("sim_settings"), false));
    }
}

fn mesh_settings(ui: &mut egui::Ui, cad: &mut Cad, open: usize) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 4)).show(ui, |ui| {
        let s = &studies(cad)[open];
        let (mut fine, mut size, mut own) = (s.fine, s.size.unwrap_or(5.0), s.size.is_some());
        ui.horizontal(|ui| {
            ui.label("Coarse");
            ui.add_enabled(!own, egui::Slider::new(&mut fine, 0.5..=3.0).show_value(false).step_by(0.25));
            ui.label("Fine");
        });
        ui.checkbox(&mut own, "Element size");
        if own {
            num_field(ui, "Size", &mut size, 0.1, 0.05..=1e4, "mm");
        }
        let size = own.then_some(size);
        // (One step back for a whole drag of the slider.)
        if (fine, size) != (s.fine, s.size) {
            if !ui.input(|i| i.pointer.primary_down()) || !ui.data(|d| d.get_temp::<bool>(egui::Id::new("sim_fine")).unwrap_or(false)) {
                cad.checkpoint();
                ui.data_mut(|d| d.insert_temp(egui::Id::new("sim_fine"), true));
            }
            let s = &mut studies_mut(cad)[open];
            (s.fine, s.size) = (fine, size);
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            ui.data_mut(|d| d.insert_temp(egui::Id::new("sim_fine"), false));
        }
        if matches!(studies(cad)[open].kind, StudyKind::Frequency | StudyKind::Buckling) {
            let mut n = studies(cad)[open].modes as f64;
            if num_field(ui, "Modes", &mut n, 1.0, 1.0..=30.0, "") && n as usize != studies(cad)[open].modes {
                cad.checkpoint();
                studies_mut(cad)[open].modes = n as usize;
            }
        }
        if ui.add_enabled(!cad.sim.busy() && cad.sim.edit.is_none(), egui::Button::new("Create Mesh")).clicked() {
            run(cad, true);
        }
    });
}

fn results(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(o) = cad.sim.outcome.clone() else { return };
    let old = !fresh(cad);
    tree_row(ui, Icon::Badged(&Icon::Plot, Badge::Eye), if old { "Results (out of date)" } else { "Results" }, 14.0, false, false, old, false);
    egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
        if !o.says.is_empty() {
            let bad = o.says[0].starts_with("It does not") && !o.says[0].starts_with("It does not buckle") || o.says[0].starts_with("It buckles");
            egui::Frame::new().fill(if bad { Color32::from_rgb(253, 236, 234) } else { Color32::from_rgb(232, 245, 233) }).inner_margin(6.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(&o.says[0]).strong());
                o.says[1..].iter().for_each(|s| { ui.label(s); });
            });
        }
    });
    for f in plots(&o) {
        if f == Field::Mode {
            continue;
        }
        if tree_row(ui, Icon::Plot, f.name(), 28.0, cad.sim.field == Some(f), false, false, false).clicked() {
            if cad.sim.field == Some(f) { cad.sim.hide() } else { cad.sim.show(f) }
        }
    }
    if let Found::Modes(m) = &o.found {
        for (i, x) in m.iter().enumerate() {
            let text = if o.study.kind == StudyKind::Buckling { format!("Mode {}: factor {}", i + 1, num(x.value)) } else { format!("Mode {}: {} Hz", i + 1, num(x.value)) };
            let on = cad.sim.field == Some(Field::Mode) && cad.sim.mode == i;
            if tree_row(ui, Icon::Plot, &text, 28.0, on, false, false, false).clicked() {
                cad.sim.mode = i;
                cad.sim.show(Field::Mode);
            }
        }
    }
    egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if cad.sim.showing() && cad.sim.field != Some(Field::Mesh) && !matches!(o.found, Found::Warm(_) | Found::Air(..) | Found::Light(..)) {
            ui.horizontal(|ui| {
                if !matches!(o.found, Found::Modes(_)) && ui.checkbox(&mut cad.sim.bent, "Deformed").changed() {
                    cad.sim.version += 1;
                }
                if ui.button(if cad.sim.play { "Stop" } else { "Animate" }).clicked() {
                    cad.sim.play = !cad.sim.play;
                    cad.sim.phase = 1.0;
                    cad.sim.version += 1;
                }
            });
            if matches!(o.found, Found::Static(_) | Found::Drop(..)) && cad.sim.bent {
                let (mut auto, was) = (cad.sim.scale.is_none(), super::show::scale(cad, &o));
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut auto, "Automatic scale").changed() {
                        cad.sim.scale = (!auto).then_some(was.max(1.0).round());
                        cad.sim.version += 1;
                    }
                    if ui.button("True scale").clicked() {
                        cad.sim.scale = Some(1.0);
                        cad.sim.version += 1;
                    }
                });
                if let Some(mut s) = cad.sim.scale {
                    if num_field(ui, "Scale", &mut s, 1.0, 0.0..=1e9, "×") {
                        cad.sim.scale = Some(s);
                        cad.sim.version += 1;
                    }
                }
            }
        }
        if matches!(o.found, Found::Light(..)) && ui.button("Save Shape as STL...").clicked() {
            super::more::save_shape(cad);
        }
        o.notes.iter().for_each(|n| { ui.label(egui::RichText::new(n).weak().size(11.5)); });
        ui.label(egui::RichText::new(format!("Solved in {} s. A guide for design, not a certificate: test what lives depend on.", num((o.seconds * 10.0).round() / 10.0))).weak().size(11.5));
    });
}

/// The PropertyManager of a fixture or load.
pub fn editor(ui: &mut egui::Ui, cad: &mut Cad) {
    let Some(mut e) = cad.sim.edit.take() else { return };
    let at = ui.cursor().min;
    let (ok, cancel) = pm_header(ui, &e.item.name.clone(), Icon::Blank);
    sign(ui.painter(), Rect::from_center_size(at + vec2(18.0, 15.0), vec2(20.0, 20.0)), Some(&e.item.what), e.item.what.holds());
    if let Some(w) = &e.error {
        egui::Frame::new().fill(Color32::from_rgb(253, 236, 234)).inner_margin(6.0).outer_margin(6.0).show(ui, |ui| ui.colored_label(Color32::from_rgb(170, 20, 20), w));
    }
    let list: Vec<What> = if e.item.what.keeps() { vec![What::Kept] } else if e.item.what.joins() { joints().iter().map(|x| x.0).collect() } else if e.item.what.holds() { fixtures().iter().map(|x| x.0).collect() } else if e.item.what.thermal() { thermals().iter().map(|x| x.0).collect() } else { loads().iter().map(|x| x.0).collect() };
    group_opt(ui, "Type", |ui| {
        combo(ui, "sim_type", e.item.what.name(), |ui| {
            for w in list {
                if ui.selectable_label(w.name() == e.item.what.name(), w.name()).clicked() && w.name() != e.item.what.name() {
                    e.item.what = w;
                    if let Some(s) = study(cad) {
                        e.item.name = s.fresh_name(&w);
                    }
                    e.error = None;
                }
            }
        });
    });
    if !e.item.what.everywhere() {
        let hint = match e.item.what {
            What::Roller => "Select flat faces",
            What::Hinge | What::Cylinder(_) | What::Bearing { .. } | What::Centrifugal { .. } => "Select cylindrical faces",
            What::Bolt { .. } => "Select the round faces of the first and the last hole",
            _ => "Select faces",
        };
        group_opt(ui, "Selection", |ui| {
            let names: Vec<String> = e.item.faces.iter().enumerate().map(|(i, _)| if super::find(cad, &e.item, i).is_some() { format!("Face<{}>", i + 1) } else { format!("Face<{}> (missing)", i + 1) }).collect();
            sel_box(ui, &names, true, hint);
            if !names.is_empty() && ui.small_button("Clear").clicked() {
                e.item.faces.clear();
                e.item.comps.clear();
            }
        });
    }
    let way = |ui: &mut egui::Ui, t: &mut Toward, reverse: &mut bool, square: bool| {
        combo(ui, "sim_way", match t { Toward::Normal => "Normal to face", Toward::X => "Along X", Toward::Y => "Along Y", Toward::Z => "Along Z" }, |ui| {
            for (w, n) in [(Toward::Normal, "Normal to face"), (Toward::X, "Along X"), (Toward::Y, "Along Y"), (Toward::Z, "Along Z")] {
                if square || w != Toward::Normal {
                    ui.selectable_value(t, w, n);
                }
            }
        });
        ui.checkbox(reverse, "Reverse direction");
    };
    if !matches!(e.item.what, What::Fixed | What::Roller | What::Hinge | What::Kept) {
        group_opt(ui, if e.item.what.holds() { "Translations" } else { "Value" }, |ui| match &mut e.item.what {
            What::Cylinder(c) => {
                ui.checkbox(&mut c[0], "Radial").on_hover_text("Cannot go away from the axis or towards it");
                ui.checkbox(&mut c[1], "Circumferential").on_hover_text("Cannot turn about the axis");
                ui.checkbox(&mut c[2], "Axial").on_hover_text("Cannot slide along the axis");
            }
            What::Moved(m) => for (i, n) in ["X", "Y", "Z"].into_iter().enumerate() {
                let mut on = m[i].is_some();
                ui.checkbox(&mut on, format!("Along {n}"));
                let mut v = m[i].unwrap_or(0.0);
                if on {
                    num_field(ui, n, &mut v, 0.01, -1e4..=1e4, "mm");
                }
                m[i] = on.then_some(v);
            },
            What::Force { newtons, toward, reverse, each } => {
                num_field(ui, "Force", newtons, 1.0, 0.0..=1e12, "N");
                way(ui, toward, reverse, true);
                ui.radio_value(each, false, "Total for all faces");
                ui.radio_value(each, true, "Per face");
            }
            What::Pressure { mpa, reverse } => {
                num_field(ui, "Pressure", mpa, 0.05, 0.0..=1e6, "MPa");
                ui.checkbox(reverse, "Reverse direction");
            }
            What::Torque { nm, reverse } => {
                num_field(ui, "Torque", nm, 0.5, 0.0..=1e9, "N·m");
                ui.checkbox(reverse, "Reverse direction");
            }
            What::Bearing { newtons, toward, reverse } => {
                num_field(ui, "Force", newtons, 1.0, 0.0..=1e12, "N");
                way(ui, toward, reverse, false);
            }
            What::Gravity { times, toward, reverse } => {
                let mut g = *times * 9.80665;
                if num_field(ui, "Gravity", &mut g, 0.1, 0.0..=1e6, "m/s²") {
                    *times = g / 9.80665;
                }
                way(ui, toward, reverse, false);
                ui.label(egui::RichText::new("It pulls against the direction, down along Y.").weak().size(11.5));
            }
            What::Centrifugal { rpm } => {
                num_field(ui, "Speed", rpm, 10.0, 0.0..=1e7, "rpm");
            }
            What::Heated { celsius } | What::Temperature { celsius } => {
                num_field(ui, "Temperature", celsius, 1.0, -273.0..=5000.0, "°C");
            }
            What::HeatPower { watts } => {
                num_field(ui, "Power", watts, 0.5, -1e9..=1e9, "W");
            }
            What::HeatFlux { w_m2 } => {
                num_field(ui, "Flux", w_m2, 10.0, -1e9..=1e9, "W/m²");
            }
            What::Convection { w_m2k, air } => {
                num_field(ui, "Coefficient", w_m2k, 0.5, 0.0..=1e6, "W/m²K");
                num_field(ui, "Around it", air, 1.0, -273.0..=5000.0, "°C");
            }
            What::Bolt { diameter, newtons } => {
                if num_field(ui, "Diameter", diameter, 1.0, 0.5..=500.0, "mm") {
                    *newtons = super::tight(*diameter);
                }
                num_field(ui, "Preload", newtons, 100.0, 0.0..=1e9, "N");
                ui.label(egui::RichText::new("Preload is 70 % of what grade 8.8 bears, unless you change it.").weak().size(11.5));
            }
            What::Radiation { emissivity, around } => {
                num_field(ui, "Emissivity", emissivity, 0.01, 0.0..=1.0, "");
                num_field(ui, "Around it", around, 1.0, -273.0..=5000.0, "°C");
            }
            _ => {}
        });
    }
    cad.sim.edit = Some(e);
    if ok {
        accept(cad);
    } else if cancel {
        cad.sim.edit = None;
    }
}
