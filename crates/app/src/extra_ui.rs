//! PropertyManager and picking of the extra features, and the small sketch
//! dialogs (equation curve, relations).

use bevy_egui::egui;
use mendy_document::extra::{CombineOp, Extra};
use mendy_document::sketch::{Constraint, DefinitionState};
use mendy_document::*;

use crate::commands::{NO_SKETCH, sel_to_plane};
use crate::scene::fmt_mm;
use crate::state::*;
use crate::ui::{group_opt, mm_field, num_field, sel_box};

/// Edge, round face or reference axis to turn about.
pub fn axis_of(cad: &Cad, s: &Sel) -> Option<AxisRef> {
    match s {
        Sel::Edge(e) => cad.out.edges.get(*e).map(|e| AxisRef::Edge(e.edge_ref())),
        Sel::Face(f) => cad.out.faces.get(*f).filter(|f| f.axis.is_some()).map(|f| AxisRef::Face(f.face_ref())),
        Sel::Feature(id) if cad.out.axes.contains_key(id) => Some(AxisRef::Feature(*id)),
        _ => None,
    }
}

/// Does this selection box take a plane?
pub fn wants_plane(k: &FeatureKind, slot: u8) -> bool {
    match k {
        FeatureKind::Extra(Extra::PlaneAngle { .. }) => slot == 0,
        FeatureKind::Extra(Extra::PlaneMid { .. }) => true,
        _ => false,
    }
}

fn flip<T>(v: &mut Vec<T>, x: T, same: impl Fn(&T) -> bool) {
    match v.iter().position(same) {
        Some(i) => {
            v.remove(i);
        }
        None => v.push(x),
    }
}

/// Give a pick to selection box `slot`. Returns true when used.
pub fn pick(cad: &mut Cad, s: Sel, slot: u8) -> bool {
    let plane = sel_to_plane(cad, &s);
    let axis = axis_of(cad, &s);
    let body = cad.body_of(&s).and_then(|b| cad.body_mark(b));
    let edge = if let Sel::Edge(e) = s { cad.out.edges.get(e).map(|e| e.edge_ref()) } else { None };
    let feature = if let Sel::Feature(id) = s { cad.doc.get(id) } else { None };
    let sketch = feature.filter(|f| matches!(f.kind, FeatureKind::Sketch { .. })).map(|f| f.id);
    let curve = feature.filter(|f| f.kind.is_curve()).map(|f| f.id).or(sketch);
    let solid = feature.filter(|f| f.kind.is_tool_feature()).map(|f| f.id);
    let Some(pm) = cad.pm.as_mut() else { return false };
    let FeatureKind::Extra(e) = &mut pm.draft else { return false };
    let mut next = slot;
    let near = |m: &BodyMark, n: &BodyMark| m.center.distance(n.center) < 1e-6;
    let used = match e {
        Extra::Combine { target, tools, .. } => match body {
            Some(m) if slot == 0 => {
                tools.retain(|t| !near(t, &m));
                *target = Some(m);
                next = 1;
                true
            }
            Some(m) if !target.as_ref().is_some_and(|t| near(t, &m)) => {
                flip(tools, m, |t| near(t, &m));
                true
            }
            _ => false,
        },
        Extra::DeleteBody { bodies, .. } | Extra::Scale { bodies, .. } => match body {
            Some(m) => {
                flip(bodies, m, |t| near(t, &m));
                true
            }
            None => false,
        },
        Extra::Rib { sketch: to, .. } | Extra::TaperHelix { sketch: to, .. } => match sketch {
            Some(id) => {
                *to = id;
                true
            }
            None => false,
        },
        Extra::Thread { edge: to, .. } => match edge {
            Some(r) => {
                *to = Some(r);
                true
            }
            None => false,
        },
        Extra::SketchPattern { features, sketch: to } | Extra::CurvePattern { features, sketch: to, .. } => match (solid, sketch) {
            (Some(id), _) => {
                flip(features, id, |x| *x == id);
                true
            }
            (None, Some(id)) => {
                *to = id;
                true
            }
            _ => false,
        },
        Extra::Axis { along, planes } => match (axis, plane) {
            (Some(a), _) => {
                *along = Some(a);
                *planes = [None, None];
                true
            }
            (None, Some(p)) => {
                *along = None;
                if planes[0].is_none() {
                    planes[0] = Some(p);
                } else {
                    planes[1] = Some(p);
                }
                true
            }
            _ => false,
        },
        Extra::PlaneAngle { base, axis: to, .. } => match (slot, plane, axis) {
            (0, Some(p), _) => {
                *base = Some(p);
                next = 1;
                true
            }
            (1, _, Some(a)) => {
                *to = Some(a);
                true
            }
            _ => false,
        },
        Extra::PlaneMid { a, b } => match plane {
            Some(p) if slot == 0 => {
                *a = Some(p);
                next = 1;
                true
            }
            Some(p) => {
                *b = Some(p);
                true
            }
            None => false,
        },
        Extra::PlaneNormal { curve: to, .. } => match curve {
            Some(id) => {
                *to = id;
                true
            }
            None => false,
        },
        Extra::Curve { .. } => false,
    };
    if used {
        pm.focus = PmFocus::Extra(next);
        pm.preview_dirty = true;
    }
    used
}

pub fn panel(ui: &mut egui::Ui, cad: &Cad, e: &mut Extra, focus: &mut PmFocus) {
    let body = |m: &BodyMark| cad.find_body(m).map(|b| cad.body_name(b)).unwrap_or_else(|| "(missing body)".to_string());
    let plane = |p: &Option<PlaneRef>| match p {
        Some(PlaneRef::Std(s)) => vec![s.name().to_string()],
        Some(PlaneRef::Feature(id)) => vec![cad.feature_name(*id)],
        Some(PlaneRef::Face(_)) => vec!["Face<1>".to_string()],
        None => vec![],
    };
    let axis = |a: &Option<AxisRef>| match a {
        Some(AxisRef::Std(s)) => vec![format!("{s:?} axis")],
        Some(AxisRef::Edge(_)) => vec!["Edge<1>".to_string()],
        Some(AxisRef::Face(_)) => vec!["Face<1>".to_string()],
        Some(AxisRef::Feature(id)) => vec![cad.feature_name(*id)],
        None => vec![],
    };
    let one = |id: FeatureId| if id == NO_SKETCH { vec![] } else { vec![cad.feature_name(id)] };
    let mut boxed = |ui: &mut egui::Ui, slot: u8, items: &[String], hint: &str| {
        if sel_box(ui, items, *focus == PmFocus::Extra(slot), hint).clicked() {
            *focus = PmFocus::Extra(slot);
        }
    };
    match e {
        Extra::Combine { target, tools, op } => {
            group_opt(ui, "Operation Type", |ui| {
                ui.radio_value(op, CombineOp::Add, "Add");
                ui.radio_value(op, CombineOp::Subtract, "Subtract");
                ui.radio_value(op, CombineOp::Common, "Common");
            });
            group_opt(ui, "Main Body", |ui| boxed(ui, 0, &target.iter().map(body).collect::<Vec<_>>(), "Click the body to keep"));
            group_opt(ui, "Bodies to Combine", |ui| boxed(ui, 1, &tools.iter().map(body).collect::<Vec<_>>(), "Click the other bodies"));
        }
        Extra::DeleteBody { bodies, keep } => {
            group_opt(ui, "Type", |ui| {
                ui.radio_value(keep, false, "Delete bodies");
                ui.radio_value(keep, true, "Keep bodies");
            });
            group_opt(ui, "Bodies", |ui| boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click bodies"));
        }
        Extra::Scale { bodies, factor, about_center } => {
            group_opt(ui, "Bodies to Scale", |ui| boxed(ui, 0, &bodies.iter().map(body).collect::<Vec<_>>(), "Click bodies (none = all of them)"));
            group_opt(ui, "Scale Parameters", |ui| {
                num_field(ui, "Factor", factor, 0.01, 0.001..=1000.0, "");
                ui.radio_value(about_center, true, "About the centroid");
                ui.radio_value(about_center, false, "About the origin");
            });
        }
        Extra::Rib { sketch, thickness, flip } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "An open sketch whose ends meet the model"));
            group_opt(ui, "Parameters", |ui| {
                mm_field(ui, "Thickness", thickness, 0.001);
                ui.checkbox(flip, "Flip material side");
            });
        }
        Extra::Thread { edge, pitch, length, reverse, left_hand } => {
            group_opt(ui, "Thread Location", |ui| boxed(ui, 0, &edge.iter().map(|_| "Edge<1>".to_string()).collect::<Vec<_>>(), "Click the circular edge at the end of a shaft or a hole"));
            group_opt(ui, "Specification", |ui| {
                egui::ComboBox::from_id_salt("thread_size").selected_text("Metric coarse pitch...").show_ui(ui, |ui| {
                    for (n, p) in [("M3", 0.5), ("M4", 0.7), ("M5", 0.8), ("M6", 1.0), ("M8", 1.25), ("M10", 1.5), ("M12", 1.75), ("M16", 2.0), ("M20", 2.5), ("M24", 3.0)] {
                        if ui.selectable_label(*pitch == p, format!("{n} x {p}")).clicked() {
                            *pitch = p;
                        }
                    }
                });
                mm_field(ui, "Pitch", pitch, 0.05);
                mm_field(ui, "Length", length, 0.05);
                ui.radio_value(left_hand, false, "Right-hand thread");
                ui.radio_value(left_hand, true, "Left-hand thread");
                ui.checkbox(reverse, "Reverse direction");
            });
        }
        Extra::SketchPattern { features, sketch } => {
            group_opt(ui, "Reference Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch with points"));
            group_opt(ui, "Features to Pattern", |ui| boxed(ui, 1, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree"));
        }
        Extra::CurvePattern { features, sketch, count } => {
            group_opt(ui, "Direction", |ui| {
                boxed(ui, 0, &one(*sketch), "A sketch with lines, arcs or splines");
                num_field(ui, "Instances", count, 0.1, 1.0..=500.0, "");
                *count = count.round();
            });
            group_opt(ui, "Features to Pattern", |ui| boxed(ui, 1, &features.iter().map(|f| cad.feature_name(*f)).collect::<Vec<_>>(), "Pick features in the tree"));
        }
        Extra::Axis { along, planes } => {
            group_opt(ui, "Selections", |ui| {
                let items = if along.is_some() { axis(along) } else { planes.iter().flat_map(plane).collect() };
                boxed(ui, 0, &items, "A round face or an edge, or two planes");
                if ui.small_button("Clear Selections").clicked() {
                    *along = None;
                    *planes = [None, None];
                }
            });
        }
        Extra::PlaneAngle { base, axis: a, angle_deg } => {
            group_opt(ui, "First Reference", |ui| {
                boxed(ui, 0, &plane(base), "A plane or planar face");
                num_field(ui, "Angle", angle_deg, 1.0, -360.0..=360.0, "°");
            });
            group_opt(ui, "Second Reference", |ui| boxed(ui, 1, &axis(a), "An edge or an axis lying along the plane"));
        }
        Extra::PlaneMid { a, b } => {
            group_opt(ui, "First Reference", |ui| boxed(ui, 0, &plane(a), "A plane or planar face"));
            group_opt(ui, "Second Reference", |ui| boxed(ui, 1, &plane(b), "A plane parallel to the first"));
        }
        Extra::PlaneNormal { curve, at_end } => {
            group_opt(ui, "Curve", |ui| {
                boxed(ui, 0, &one(*curve), "A sketch or a curve");
                ui.radio_value(at_end, false, "At the start");
                ui.radio_value(at_end, true, "At the end");
            });
        }
        Extra::Curve { points, closed } => {
            group_opt(ui, "Points (X, Y, Z)", |ui| {
                let mut del = None;
                for (i, p) in points.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut p.x).speed(0.5).max_decimals(3));
                        ui.add(egui::DragValue::new(&mut p.y).speed(0.5).max_decimals(3));
                        ui.add(egui::DragValue::new(&mut p.z).speed(0.5).max_decimals(3));
                        if ui.small_button("x").clicked() {
                            del = Some(i);
                        }
                    });
                }
                if let Some(i) = del {
                    points.remove(i);
                }
                ui.horizontal(|ui| {
                    if ui.button("Add").clicked() {
                        let p = points.last().copied().unwrap_or(DVec3::ZERO) + DVec3::X * 10.0;
                        points.push(p);
                    }
                    if ui.button("Browse...").clicked() {
                        let text = rfd::FileDialog::new().add_filter("Points", &["txt", "csv", "sldcrv"]).pick_file().and_then(|f| std::fs::read_to_string(f).ok());
                        let read: Vec<DVec3> = text
                            .unwrap_or_default()
                            .lines()
                            .filter_map(|l| {
                                let n: Vec<f64> = l.split([',', ';', ' ', '\t']).filter_map(|w| w.trim().trim_end_matches("mm").parse().ok()).collect();
                                (n.len() >= 3).then(|| DVec3::new(n[0], n[1], n[2]))
                            })
                            .collect();
                        if read.len() >= 2 {
                            *points = read;
                        }
                    }
                });
                ui.checkbox(closed, "Closed");
            });
        }
        Extra::TaperHelix { sketch, pitch, revolutions, taper_deg, spiral, clockwise, reverse } => {
            group_opt(ui, "Sketch", |ui| boxed(ui, 0, &one(*sketch), "A sketch holding one circle"));
            group_opt(ui, "Parameters", |ui| {
                ui.radio_value(spiral, false, "Tapered helix");
                ui.radio_value(spiral, true, "Flat spiral");
                mm_field(ui, "Pitch", pitch, 0.001);
                num_field(ui, "Revolutions", revolutions, 0.1, 0.1..=200.0, "");
                if !*spiral {
                    num_field(ui, "Taper", taper_deg, 1.0, -80.0..=80.0, "°");
                }
                ui.checkbox(reverse, "Reverse direction");
                ui.radio_value(clockwise, true, "Clockwise");
                ui.radio_value(clockwise, false, "Counterclockwise");
            });
        }
    }
}

// ---------------------------------------------------------------------
// Sketch helpers
// ---------------------------------------------------------------------

pub fn fully_define(cad: &mut Cad) {
    if cad.sketch.is_none() {
        return;
    }
    cad.checkpoint();
    let Some(sk) = cad.active_sketch_mut() else { return };
    let n = define::fully_define(sk);
    let done = sk.state() == DefinitionState::FullyDefined;
    if n == 0 {
        cad.undo.pop();
    }
    cad.set_status(format!("{n} relations and dimensions added. {}", if done { "The sketch is fully defined." } else { "Some geometry is still free." }));
}

/// Join ends that nearly meet and mark the ones that stay open.
pub fn repair(cad: &mut Cad) {
    let Some(sk) = cad.active_sketch() else { return };
    let (_, pairs) = define::open_ends(sk);
    if !pairs.is_empty() {
        cad.checkpoint();
        if let Some(sk) = cad.active_sketch_mut() {
            for (a, b) in &pairs {
                crate::sketch_mode::add_checked(sk, Constraint::Coincident(*a, *b));
            }
        }
    }
    let Some(sk) = cad.active_sketch() else { return };
    let (ends, _) = define::open_ends(sk);
    let msg = if ends.is_empty() { "No open ends.".to_string() } else { format!("{} open end(s), marked in red.", ends.len()) };
    cad.eval.open_ends = ends;
    cad.set_status(if pairs.is_empty() { msg } else { format!("{} gap(s) closed. {msg}", pairs.len()) });
}

pub fn dialogs(ctx: &egui::Context, cad: &mut Cad) {
    if cad.sketch.is_none() {
        cad.eval.curve_open = false;
        cad.eval.relations = false;
        cad.eval.open_ends.clear();
        return;
    }
    if cad.eval.curve_open {
        let mut open = true;
        let mut ok = false;
        egui::Window::new("Equation Driven Curve").open(&mut open).resizable(false).show(ctx, |ui| {
            let (text, x0, x1) = &mut cad.eval.curve;
            ui.horizontal(|ui| {
                ui.label("y =");
                ui.add(egui::TextEdit::singleline(text).desired_width(220.0).hint_text("10 * sin(x * 9)"));
            });
            num_field(ui, "X start", x0, 0.5, -1e5..=1e5, "mm");
            num_field(ui, "X end", x1, 0.5, -1e5..=1e5, "mm");
            ui.label(egui::RichText::new("Global variables can be used, in quotes.").weak());
            ok = ui.button("OK").clicked();
        });
        if ok {
            let (text, x0, x1) = cad.eval.curve.clone();
            let doc = cad.doc.clone();
            open = !crate::sketch_mode::run_op(cad, |s| define::equation_curve(s, &text, x0, x1, &mut |n: &str| doc.eval_var(n)).map(|_| true));
        }
        cad.eval.curve_open = open;
    }
    if cad.eval.relations {
        let mut open = true;
        let mut del = None;
        let rows: Vec<(usize, String, bool)> = cad
            .active_sketch()
            .map(|sk| {
                sk.live_constraints()
                    .map(|(i, c)| {
                        let value = c.kind.display_value().map(|v| format!("  {}", fmt_mm(v))).unwrap_or_default();
                        (i, format!("{}{value}{}", c.kind.name(), if c.driven { "  (driven)" } else { "" }), sk.report.bad_constraints.contains(&i))
                    })
                    .collect()
            })
            .unwrap_or_default();
        egui::Window::new("Display/Delete Relations").open(&mut open).default_width(280.0).show(ctx, |ui| {
            egui::ComboBox::from_id_salt("rel_filter").selected_text(if cad.eval.only_bad { "Over defining" } else { "All in this sketch" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut cad.eval.only_bad, false, "All in this sketch");
                ui.selectable_value(&mut cad.eval.only_bad, true, "Over defining");
            });
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (i, text, bad) in &rows {
                    if cad.eval.only_bad && !bad {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button("x").clicked() {
                            del = Some(*i);
                        }
                        let t = egui::RichText::new(text.as_str());
                        let t = if *bad { t.color(egui::Color32::from_rgb(190, 0, 0)) } else { t };
                        if ui.selectable_label(cad.is_selected(Sel::SkConstraint(*i)), t).clicked() {
                            cad.selection = vec![Sel::SkConstraint(*i)];
                        }
                    });
                }
            });
        });
        cad.eval.relations = open;
        if let Some(i) = del {
            cad.checkpoint();
            cad.selection.clear();
            if let Some(sk) = cad.active_sketch_mut() {
                sk.delete_constraint(i);
                sk.solve();
            }
        }
    }
}
