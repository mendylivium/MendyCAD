//! The dimensions of a sketch or feature selected in the tree, on the model;
//! with Annotations ▸ Show Feature Dimensions, those of all the features. A
//! click on one changes it, without its sketch or feature being opened.

use bevy::math::DVec3;
use bevy_egui::egui::{self, Color32, FontId, Pos2, Rect, Stroke, pos2, vec2};
use mendy_document::equation::{DimInfo, DimKey, sketch_dims};
use mendy_document::*;

use crate::state::{Cad, Sel};
use crate::view::ViewInfo;

/// Where the text of a dimension goes.
#[derive(Clone)]
enum At {
    /// Where it was put in its sketch, with these lines and arrows.
    Flat { text: DVec3, lines: Vec<(DVec3, DVec3)>, arrows: Vec<(DVec3, DVec3)> },
    /// Beside a length from here to there.
    Along(DVec3, DVec3),
    /// At the end of a leader from here.
    Leader(DVec3),
}

#[derive(Clone)]
pub struct Tag {
    pub key: DimKey,
    text: String,
    at: At,
    /// It hangs on an entity that lost its edge: red.
    lost: bool,
}

/// The dimension being changed: which, what is typed, where, and whether it
/// has just been opened.
#[derive(Clone)]
pub struct Editing {
    key: DimKey,
    text: String,
    at: Pos2,
    fresh: bool,
}

#[derive(Default)]
pub struct Tags {
    /// Shown?
    pub on: bool,
    /// The one under the pointer: nothing behind it is picked.
    pub hot: Option<DimKey>,
    pub edit: Option<Editing>,
    /// What the list was made for, and the list.
    made: Option<(u64, u64, usize, usize, mendy_document::units::Units, Option<Vec<FeatureId>>)>,
    list: Vec<Tag>,
}

/// Whose dimensions are shown, if not those of all: what is selected in the
/// tree, a feature with its sketch, and (`also`) the sketch pointed at.
fn chosen(cad: &Cad, also: bool) -> Option<Vec<FeatureId>> {
    if cad.tags.on {
        return None;
    }
    let mut out: Vec<FeatureId> = vec![];
    let mut put = |id: FeatureId| if !out.contains(&id) { out.push(id) };
    for s in &cad.selection {
        if let Sel::Feature(id) = s {
            put(*id);
            if let Some(k) = cad.doc.get(*id).and_then(|f| f.kind.sketch_input()) {
                put(k);
            }
        }
    }
    if let Some(Sel::Feature(id)) = cad.hover.filter(|h| also && matches!(h, Sel::Feature(id) if cad.doc.sketch(*id).is_some())) {
        put(id);
    }
    Some(out)
}

/// All of them, of the features built; or of these only.
fn all(cad: &Cad, only: Option<&[FeatureId]>) -> Vec<Tag> {
    let mut out = vec![];
    let numbers = cad.doc.dims();
    for f in cad.doc.features.iter().take(cad.doc.active_len()).filter(|f| !f.suppressed && only.is_none_or(|o| o.contains(&f.id))) {
        let sum = |key: DimKey, t: String| if cad.doc.link(key).is_some() { format!("Σ {t}") } else { t };
        if let Some(sk) = cad.doc.sketch(f.id) {
            let Some(frame) = cad.out.frames.get(&f.id) else { continue };
            for (index, c) in sketch_dims(sk) {
                let c = &sk.constraints[c];
                let lost = cad.lost.get(&f.id).is_some_and(|l| crate::scene::on_lost(sk, l, &c.kind));
                let Some(g) = crate::scene::dim_geometry(sk, &c.kind, c.label) else { continue };
                let key = DimKey { feature: f.id, index };
                let w = |p| frame.to_world(p);
                let text = if c.driven { format!("({})", g.text) } else { sum(key, g.text) };
                let ways = |p| frame.to_world(p) - frame.to_world(bevy::math::DVec2::ZERO);
                out.push(Tag { key, text, at: At::Flat { text: w(g.text_pos), lines: g.lines.iter().map(|l| (w(l.0), w(l.1))).collect(), arrows: g.arrows.iter().map(|a| (w(a.0), ways(a.1))).collect() }, lost });
            }
            continue;
        }
        for d in numbers.iter().filter(|d| d.key.feature == f.id) {
            let t = shown(d);
            if let (FeatureKind::Extrude { sketch, cut, params }, 1) = (&f.kind, d.key.index) {
                if let Some((a, b)) = depth(cad, *sketch, *cut, params) {
                    out.push(Tag { key: d.key, text: sum(d.key, t), at: At::Along(a, b), lost: false });
                }
                continue;
            }
            if let Some((spot, text)) = crate::drawing::layout::feature_dim(&cad.doc, &cad.out, f, d.key.index, d.value, &t) {
                out.push(Tag { key: d.key, text: sum(d.key, text), at: At::Leader(spot), lost: false });
            }
        }
    }
    // Those that can make room for others last.
    out.sort_by_key(|t| matches!(t.at, At::Leader(_)));
    out
}

fn shown(d: &DimInfo) -> String {
    if d.length { crate::scene::fmt_mm(d.value) } else { crate::scene::fmt_num(d.value) }
}

/// The depth of an extrusion: from its sketch to its end, at a corner of it.
fn depth(cad: &Cad, sketch: FeatureId, cut: bool, p: &ExtrudeParams) -> Option<(DVec3, DVec3)> {
    let frame = cad.out.frames.get(&sketch)?.offset(p.start_offset);
    let dir = if cut != p.reverse { -frame.normal() } else { frame.normal() };
    let (from, to) = match p.end {
        EndCondition::Blind => (0.0, p.depth),
        EndCondition::MidPlane => (-p.depth / 2.0, p.depth / 2.0),
        _ => return None,
    };
    let (_, hi) = cad.doc.sketch(sketch)?.bounds()?;
    let c = frame.to_world(hi);
    Some((c + dir * from, c + dir * to))
}

/// Can they be shown now? (Not over a sketch or a feature being edited.)
fn wanted(cad: &Cad) -> bool {
    (cad.tags.on || cad.tags.edit.is_some() || cad.selection.iter().chain(&cad.hover).any(|s| matches!(s, Sel::Feature(_)))) && cad.sketch.is_none() && cad.pm.is_none() && !cad.in_assembly() && !cad.in_drawing && !cad.home
}

pub fn draw(ctx: &egui::Context, painter: &egui::Painter, vp: Rect, cad: &mut Cad, vi: &ViewInfo) {
    cad.tags.hot = None;
    if !wanted(cad) {
        cad.tags.edit = None;
        return;
    }
    let only = chosen(cad, true);
    let now = (cad.edits, cad.shape_version, cad.undo.len(), cad.redo.len(), crate::units::now(), only);
    if cad.tags.made.as_ref() != Some(&now) {
        cad.tags.list = all(cad, now.5.as_deref());
        cad.tags.made = Some(now);
    }
    let list = std::mem::take(&mut cad.tags.list);
    let s = |p: DVec3| { let q = vi.to_screen_d(p); pos2(q.x, q.y) };
    let prefs = crate::prefs::get();
    let lum = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let dark = (lum(prefs.top) + lum(prefs.bottom)) / 2.0 < 0.45;
    let k = |x: f32| if dark { x + (1.0 - x) * 0.5 } else { x * 0.8 };
    let plain = { let c = prefs.dims.map(|x| (k(x) * 255.0) as u8); Color32::from_rgb(c[0], c[1], c[2]) };
    let (lit, picked) = (Color32::from_rgb(255, 120, 0), Color32::from_rgb(20, 110, 255));
    let red = if dark { Color32::from_rgb(255, 110, 100) } else { Color32::from_rgb(200, 0, 0) };
    // Only what is not behind a window or a menu.
    let mouse = ctx.pointer_latest_pos().filter(|p| vp.contains(*p) && !ctx.layer_id_at(*p).is_some_and(crate::ui::is_ui_layer));
    let middle = { let e = cad.out.faces.iter().map(|f| f.center).fold((DVec3::ZERO, 0.0), |a, c| (a.0 + c, a.1 + 1.0)); s(e.0 / f64::max(e.1, 1.0)) };

    // Places first, so that the one under the pointer is known.
    let mut places: Vec<(usize, Rect, std::sync::Arc<egui::Galley>, Vec<[Pos2; 2]>, Vec<(Pos2, egui::Vec2)>)> = vec![];
    for (i, t) in list.iter().enumerate() {
        let g = painter.layout_no_wrap(t.text.clone(), FontId::proportional(13.0), plain);
        let size = g.size() + vec2(6.0, 2.0);
        let (mut lines, mut arrows) = (vec![], vec![]);
        let (mut at, moves) = match &t.at {
            At::Flat { text, lines: l, arrows: a } => {
                lines.extend(l.iter().map(|l| [s(l.0), s(l.1)]));
                arrows.extend(a.iter().map(|(p, d)| { let q = s(*p); (q, (s(*p + *d) - q).normalized()) }));
                // No room between them: the arrows come from outside.
                if let [(a, u), (b, w)] = arrows[..] {
                    if u.dot(w) < -0.99 && a.distance(b) < 40.0 && !t.text.contains('Ø') {
                        lines.extend([[a, a + u * 18.0], [b, b + w * 18.0]]);
                        arrows = vec![(a, -u), (b, -w)];
                    }
                }
                (s(*text), 0)
            }
            At::Along(a, b) => {
                let (a, b) = (s(*a), s(*b));
                let u = (b - a).normalized();
                let n = vec2(-u.y, u.x);
                // Outward, clear of the model.
                let n = if (a + (b - a) * 0.5 - middle).dot(n) < 0.0 { -n } else { n };
                if (b - a).length() < 8.0 {
                    lines.push([a, a + vec2(24.0, -24.0)]);
                    (a + vec2(24.0, -24.0), 12)
                } else {
                    let (c, d) = (a + n * 24.0, b + n * 24.0);
                    lines.extend([[a + n * 3.0, a + n * 29.0], [b + n * 3.0, b + n * 29.0], [c, d]]);
                    arrows.extend([(c, -u), (d, u)]);
                    (c + (d - c) * 0.5, 0)
                }
            }
            At::Leader(p) => (s(*p) + vec2(30.0, -30.0), 12),
        };
        if !vp.expand(40.0).contains(at) {
            continue;
        }
        // One under the other, where several are at one place.
        for _ in 0..moves {
            let r = Rect::from_center_size(at, size);
            if !places.iter().any(|p| p.1.intersects(r)) {
                break;
            }
            at.y += size.y + 1.0;
        }
        if let At::Leader(p) = &t.at {
            let p = s(*p);
            let end = pos2(at.x - size.x / 2.0, at.y);
            lines.push([p, end]);
            arrows.push((p, (p - end).normalized()));
        }
        places.push((i, Rect::from_center_size(at, size), g, lines, arrows));
    }
    // (Those of a sketch only pointed at go as soon as the pointer is on them.)
    let stay = chosen(cad, false);
    let hot = mouse.and_then(|m| places.iter().rposition(|p| p.1.contains(m) && stay.as_ref().is_none_or(|s| s.contains(&list[p.0].key.feature))));
    for (n, (i, r, g, lines, arrows)) in places.iter().enumerate() {
        let t = &list[*i];
        let col = if hot == Some(n) { lit } else if cad.tags.on && cad.is_selected(Sel::Feature(t.key.feature)) { picked } else if t.lost { red } else { plain };
        let kp = crate::theme::keep(painter, vp);
        for l in lines {
            kp.line_segment(*l, Stroke::new(1.0, col));
        }
        for (tip, d) in arrows {
            let n = vec2(-d.y, d.x);
            kp.add(egui::Shape::convex_polygon(vec![*tip, *tip - *d * 9.0 + n * 3.0, *tip - *d * 9.0 - n * 3.0], col, Stroke::NONE));
        }
        let back = if dark { Color32::from_rgba_unmultiplied(34, 38, 46, 235) } else { Color32::from_rgba_unmultiplied(238, 242, 248, 245) };
        kp.rect_filled(*r, 2.0, back);
        kp.galley_with_override_text_color(r.min + vec2(3.0, 1.0), g.clone(), col);
    }
    if let Some(n) = hot {
        let (key, r) = (list[places[n].0].key, places[n].1);
        cad.tags.hot = Some(key);
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        let tip = format!("D{}@{}", key.index, cad.feature_name(key.feature));
        let tip = match cad.doc.link(key) { Some(e) => format!("{tip} = {}", e.trim_start_matches('=')), None => tip };
        let g = painter.layout_no_wrap(tip, FontId::proportional(12.0), Color32::from_rgb(40, 40, 40));
        let b = Rect::from_min_size(r.left_bottom() + vec2(0.0, 4.0), g.size() + vec2(8.0, 4.0));
        painter.rect(b, 2.0, Color32::from_rgb(255, 255, 225), Stroke::new(1.0, Color32::from_rgb(170, 170, 150)), egui::StrokeKind::Inside);
        painter.galley(b.min + vec2(4.0, 2.0), g, Color32::BLACK);
        let (once, more) = ctx.input(|i| (i.pointer.primary_clicked(), i.modifiers.command || i.modifiers.shift));
        if once {
            // (Where only those of what is selected are shown, it stays so.)
            if cad.tags.on {
                cad.toggle_select(Sel::Feature(key.feature), more);
            }
            if !more && cad.tags.edit.as_ref().is_none_or(|e| e.key != key) {
                open(cad, key, r.right_bottom());
            }
        }
    }
    cad.tags.list = list;
    editor(ctx, vp, cad);
}

/// The value of a dimension opened to be typed.
fn open(cad: &mut Cad, key: DimKey, at: Pos2) {
    let Some(d) = cad.doc.dims().into_iter().find(|d| d.key == key) else { return };
    let driven = cad.doc.sketch(key.feature).is_some_and(|s| sketch_dims(s).iter().any(|x| x.0 == key.index && s.constraints[x.1].driven));
    if driven {
        cad.set_status("A driven dimension only measures; it cannot be changed.");
        return;
    }
    let text = match cad.doc.link(key) {
        Some(e) => format!("={}", e.trim_start_matches('=')),
        None if d.length => crate::units::now().exact(d.value),
        None => crate::scene::fmt_num(d.value),
    };
    cad.tags.edit = Some(Editing { key, text, at, fresh: true });
}

fn editor(ctx: &egui::Context, vp: Rect, cad: &mut Cad) {
    let Some(mut e) = cad.tags.edit.clone() else { return };
    let Some(d) = cad.doc.dims().into_iter().find(|d| d.key == e.key) else {
        cad.tags.edit = None;
        return;
    };
    let at = (e.at + vec2(8.0, 6.0)).clamp(vp.min + vec2(4.0, 4.0), (vp.max - vec2(260.0, 90.0)).max(vp.min + vec2(4.0, 4.0)));
    let (mut apply, mut close) = (false, false);
    egui::Area::new("dim_tag_edit".into()).fixed_pos(at).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Modify").strong());
                ui.label(egui::RichText::new(d.name.as_str()).weak());
            });
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut e.text).desired_width(200.0).font(FontId::monospace(14.0)));
                crate::screen_keys::hint(&r, "0");
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply = true;
                } else if !r.has_focus() {
                    r.request_focus();
                }
                // The old value is selected, so that typing replaces it: again at
                // every frame until something is done, as getting the focus
                // drops the selection.
                let used = ui.input(|i| i.events.iter().any(|x| matches!(x, egui::Event::Key { pressed: true, .. } | egui::Event::Text(_) | egui::Event::PointerButton { pressed: true, .. })));
                if r.changed() || r.has_focus() && !r.gained_focus() && used {
                    e.fresh = false;
                }
                if e.fresh {
                    let mut st = egui::TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
                    let n = e.text.chars().count();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                    egui::TextEdit::store_state(ui.ctx(), r.id, st);
                }
                if d.length {
                    ui.label(crate::units::sym());
                }
            });
            ui.horizontal(|ui| {
                apply |= crate::icons::icon_button(ui, crate::icons::Icon::Check, 18.0, None, false, true, "Save the current value and exit").clicked();
                close |= crate::icons::icon_button(ui, crate::icons::Icon::Cross, 18.0, None, false, true, "Restore the original value and exit").clicked();
            });
            close |= ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
    });
    if apply && !close {
        close = crate::drawing::ui::set_dimension(cad, &d, e.text.trim());
    }
    cad.tags.edit = if close { None } else { Some(e) };
}

/// The row of the tree, and what it can do.
pub fn row(ui: &mut egui::Ui, cad: &mut Cad) {
    let r = crate::ui::tree_row(ui, crate::icons::Icon::Folder, "Annotations", 14.0, false, false, !cad.tags.on, false);
    let tip = if cad.tags.on { "The dimensions of the part are shown: click one to change it. Double-click here to hide them." } else { "Double-click to show the dimensions of all the features on the model." };
    let r = r.on_hover_text(tip);
    if r.double_clicked() {
        cad.tags.on = !cad.tags.on;
    }
    r.context_menu(|ui| {
        if menu(ui, cad, "Show Feature Dimensions") {
            ui.close();
        }
    });
}

/// Shown or not, in a menu.
pub fn menu(ui: &mut egui::Ui, cad: &mut Cad, text: &str) -> bool {
    crate::icons::menu_check(ui, &mut cad.tags.on, crate::icons::Icon::SmartDim, text).changed()
}


/// What is shown now, as text (for the tests).
#[cfg(test)]
pub fn shown_now(cad: &Cad) -> Vec<(DimKey, String)> {
    if !wanted(cad) {
        return vec![];
    }
    all(cad, chosen(cad, true).as_deref()).into_iter().map(|t| (t.key, t.text)).collect()
}
