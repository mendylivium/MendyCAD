//! Equations typed into number fields: `=` opens them, with the list of global
//! variables, functions and dimensions. The fields of a feature keep theirs;
//! others take the value.

use std::cell::RefCell;

use bevy_egui::egui::{self, Color32, FontId, Rect, Sense, pos2, vec2};
use mendy_document::FeatureKind;
use mendy_document::equation::{GlobalVar, VarKind};

use crate::state::Cad;

struct Edit {
    id: egui::Id,
    text: String,
    slot: Option<usize>,
    length: bool,
    unit: String,
    now: f64,
    rect: Rect,
    /// Drawn in this frame.
    seen: bool,
    focus: bool,
    /// Enter was pressed, or the mouse clicked elsewhere.
    enter: bool,
    left: bool,
    cancel: bool,
    popup: Option<Rect>,
    error: Option<String>,
}

#[derive(Default)]
struct State {
    /// Addresses of the values of the feature in the PropertyManager.
    slots: Vec<(usize, usize)>,
    links: Vec<(usize, String)>,
    edit: Option<Edit>,
    give: Option<(egui::Id, f64)>,
    /// A drawing is in front: its fields take numbers only.
    off: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// The fields that follow belong to this feature. It must stay where it is.
pub fn enter(draft: &mut FeatureKind, links: &[(usize, String)]) {
    STATE.with_borrow_mut(|s| {
        s.slots = draft.number_places();
        s.links = links.to_vec();
    });
}

pub fn leave() {
    STATE.with_borrow_mut(|s| {
        s.slots.clear();
        s.links.clear();
    });
}

/// A copy that a field edits in place of the value.
pub fn stands_for<T>(copy: &T, index: usize) {
    STATE.with_borrow_mut(|s| s.slots.push((copy as *const T as usize, index)));
}

pub enum Field {
    Plain,
    /// It was drawn here.
    Done,
    Value(f64),
}

fn slot_of(s: &State, place: usize) -> Option<usize> {
    s.slots.iter().rev().find(|x| x.0 == place).map(|x| x.1)
}

/// Begin with this text.
#[allow(clippy::too_many_arguments)]
pub fn begin(id: egui::Id, place: usize, text: &str, rect: Rect, unit: &str, now: f64) {
    STATE.with_borrow_mut(|s| {
        let slot = slot_of(s, place);
        s.edit = Some(Edit { id, text: text.into(), slot, length: unit == "mm", unit: unit.into(), now, rect, seen: true, focus: true, enter: false, left: false, cancel: false, popup: None, error: None });
    });
}

/// The inside of a field, if there is an equation in it.
pub fn show(ui: &mut egui::Ui, id: egui::Id, place: usize, rect: Rect, unit: &str, now: f64, shown: &str) -> Field {
    let mut open = None;
    let field = STATE.with_borrow_mut(|s| {
        if let Some((_, v)) = s.give.take_if(|g| g.0 == id) {
            return Field::Value(v);
        }
        if let Some(e) = s.edit.as_mut().filter(|e| e.id == id) {
            e.seen = true;
            e.rect = rect;
            let te = egui::Id::new("field_equation");
            let r = ui.put(rect.shrink(1.0), egui::TextEdit::singleline(&mut e.text).id(te).font(FontId::proportional(12.5)).margin(egui::Margin::symmetric(5, 1)));
            if std::mem::take(&mut e.focus) {
                r.request_focus();
                let end = egui::text::CCursor::new(e.text.chars().count());
                let mut st = egui::TextEdit::load_state(ui.ctx(), te).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                egui::TextEdit::store_state(ui.ctx(), te, st);
            }
            if r.changed() {
                e.error = None;
            }
            if r.lost_focus() {
                let (enter, esc, at) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.pointer.latest_pos()));
                if enter {
                    e.enter = true;
                } else if esc {
                    e.cancel = true;
                } else if at.zip(e.popup).is_some_and(|(q, p)| p.contains(q)) {
                    e.focus = true;
                } else {
                    e.left = true;
                }
            }
            return Field::Done;
        }
        let Some(expr) = slot_of(s, place).and_then(|n| s.links.iter().find(|l| l.0 == n)).map(|l| l.1.clone()) else { return Field::Plain };
        let r = ui.interact(rect, id.with("linked"), Sense::click());
        let green = Color32::from_rgb(20, 120, 50);
        if r.hovered() {
            ui.painter().rect_filled(rect.shrink(1.0), 0.0, Color32::from_rgb(236, 246, 238));
        }
        // No font need have the sign.
        let c = pos2(rect.left() + 11.0, rect.center().y);
        ui.painter().add(egui::Shape::line([vec2(4.0, -5.0), vec2(-4.0, -5.0), vec2(0.5, 0.0), vec2(-4.0, 5.0), vec2(4.0, 5.0)].map(|d| c + d).to_vec(), egui::Stroke::new(1.5, green)));
        ui.painter_at(rect).text(rect.center() + vec2(6.0, 0.0), egui::Align2::CENTER_CENTER, shown, FontId::proportional(12.5), Color32::from_rgb(25, 28, 34));
        if r.on_hover_text(format!("= {expr}")).clicked() {
            open = Some(format!("={expr}"));
        }
        Field::Done
    });
    if let Some(t) = open {
        begin(id, place, &t, rect, unit, now);
    }
    field
}

/// Was `=` typed or pasted into this field?
pub fn typed(ui: &egui::Ui) -> Option<String> {
    if STATE.with_borrow(|s| s.off) {
        return None;
    }
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Text(t) | egui::Event::Paste(t) if t.trim_start().starts_with('=') => Some(t.trim_start().to_string()),
            _ => None,
        })
    })
}

/// The list under the field, and what was typed once it is done.
pub fn popup(ctx: &egui::Context, cad: &mut Cad) {
    STATE.with_borrow_mut(|s| s.off = cad.in_drawing);
    let Some(mut e) = STATE.with_borrow_mut(|s| s.edit.take()) else { return };
    if !std::mem::take(&mut e.seen) || e.cancel {
        return;
    }
    let expr = e.text.trim().strip_prefix('=').map(|t| t.trim().to_string());
    if e.enter || e.left {
        let value = match &expr {
            Some(t) if t.is_empty() => Err("Type an equation after the = sign.".to_string()),
            Some(t) => cad.doc.eval_number(t),
            None => if e.length { crate::units::parse(&e.text) } else { crate::ui::eval_expr(e.text.trim().trim_end_matches(['°', '%'])) }.ok_or("Enter a number, or an equation that starts with =.".to_string()),
        };
        let done = value.and_then(|v| {
            match (e.slot, &mut cad.pm) {
                (Some(n), Some(pm)) => {
                    if !pm.draft.set_number(n, v) {
                        return Err(format!("This cannot be {}.", crate::scene::fmt_num(v)));
                    }
                    pm.links.retain(|l| l.0 != n);
                    pm.links.extend(expr.clone().map(|t| (n, t)));
                    pm.preview_dirty = true;
                }
                _ => STATE.with_borrow_mut(|s| s.give = Some((e.id, v))),
            }
            Ok(())
        });
        match done {
            Ok(()) => {
                ctx.request_repaint();
                return;
            }
            Err(msg) if e.left => {
                cad.set_status(msg);
                return;
            }
            Err(msg) => {
                e.error = Some(msg);
                (e.enter, e.focus) = (false, true);
            }
        }
    }
    e.popup = None;
    if let Some(t) = expr {
        let own = e.slot.zip(cad.pm.as_ref().and_then(|p| p.editing)).map(|(n, f)| format!("D{n}@{}", cad.feature_name(f))).unwrap_or_default();
        let mut pick = crate::equations_ui::EquationPick::default();
        let area = egui::Area::new("field_eq_popup".into()).fixed_pos(e.rect.left_bottom() + vec2(0.0, 2.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                // Not the size it had for a shorter list.
                ui.set_max_size(vec2(320.0, 340.0));
                // What is wrong with the equation itself, the list says.
                if let Some(m) = e.error.as_ref().filter(|m| cad.doc.eval_value(&t).err().as_ref() != Some(*m)) {
                    ui.label(egui::RichText::new(m).color(Color32::from_rgb(190, 0, 0)));
                }
                if e.slot.is_none() {
                    ui.label(egui::RichText::new("This field takes the value; it does not keep the equation.").weak());
                }
                pick = crate::equations_ui::equation_menu(ui, cad, &t, &own, &e.unit);
            });
        });
        e.popup = Some(area.response.rect);
        if let Some(x) = pick.expr {
            e.text = format!("={x}");
            e.focus = true;
        }
        if let Some(name) = pick.create {
            e.text = format!("=\"{name}\"");
            e.focus = true;
            cad.checkpoint();
            cad.doc.globals.push(GlobalVar { name, kind: VarKind::Number, source: crate::scene::fmt_num(e.now), comment: String::new() });
        }
    }
    STATE.with_borrow_mut(|s| s.edit = Some(e));
}
