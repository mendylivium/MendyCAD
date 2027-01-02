//! Part-mode viewport input and global keyboard shortcuts.

use bevy::prelude::*;
use mendy_document::*;

use crate::camera::{CadCamera, StdView, fit_scale, normal_to, usable_box};
use crate::commands::{self, KernelRes, ViewRequest};
use crate::scene::waiting_for_plane;
use crate::state::*;
use crate::ui::UiLayout;
use crate::view::{ViewInfo, pick_part};

pub fn part_input(mut cad: ResMut<Cad>, vi: Res<ViewInfo>, buttons: Res<ButtonInput<MouseButton>>, keys: Res<ButtonInput<KeyCode>>, layout: Res<UiLayout>) {
    crate::sketch3d::tick(&mut cad);
    // Shift picks transparent components (see `Cad::clicked_through`).
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if cad.shift_pick != shift {
        cad.shift_pick = shift;
    }
    // (What is lit is found again below, or while sketching.)
    if !cad.ghost_hot.is_empty() && (!vi.over_viewport || cad.sketch.as_ref().is_none_or(|s| s.tool != SketchTool::Convert)) {
        cad.ghost_hot.clear();
    }
    // Components are dragged as well as selected (see `assembly`).
    let assembly = cad.in_assembly();
    if cad.sketch.is_some() || (assembly && !cad.eval.measure) {
        return;
    }
    // An appearance dragged from the library or waiting for where it goes.
    if cad.look_drag.is_some() || cad.look_drop.is_some() {
        return;
    }
    let Some(cur) = vi.cursor else { return };
    if drag_handle(&mut cad, &vi, cur, &buttons) || drag_trim(&mut cad, &vi, cur, &buttons) || crate::evaluate::drag_section(&mut cad, &vi, cur, &buttons) || crate::cam::drag(&mut cad, &vi, cur, &buttons) {
        cad.hover = None;
        return;
    }
    if !vi.over_viewport {
        // Select Other lights what is pointed at in its list.
        if cad.select_other.is_none() && cad.hover.is_some_and(|h| !matches!(h, Sel::Feature(_) | Sel::Plane(_) | Sel::Body(_))) {
            cad.hover = None;
        }
        return;
    }
    // On a dimension shown on the model: it, not what is behind it.
    if cad.tags.hot.is_some() {
        cad.hover = None;
        return;
    }
    // Areas of the sketch for Selected Contours take the pointer first.
    if crate::contours::input(&mut cad, &vi, cur, buttons.just_pressed(MouseButton::Left)) {
        cad.hover = None;
        return;
    }
    if cad.contour_hot.is_some() {
        cad.hover = None;
        return;
    }
    // While the view turns, pans or zooms, nothing under the cursor is
    // looked for or lit.
    if buttons.pressed(MouseButton::Middle) {
        cad.hover = None;
        return;
    }
    if cad.points.is_some() && crate::plugins::points::input(&mut cad, &vi, cur, buttons.just_pressed(MouseButton::Left), buttons.pressed(MouseButton::Left)) {
        return;
    }
    let waiting = waiting_for_plane(&cad);
    let hit = pick_part(&cad, &vi, cur, waiting);
    cad.hover = hit;
    let additive = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::ShiftLeft, KeyCode::ShiftRight]) || (cad.eval.measure && cad.pm.is_none()) || cad.look_edit.is_some();

    if let (true, Some(crate::looks_ui::Edit::Decal { .. })) = (buttons.just_pressed(MouseButton::Left), cad.look_edit.as_deref()) {
        if let Some((f, t)) = crate::view::pick_face(&cad, &vi, cur) {
            let (o, d) = vi.ray(cur);
            crate::looks_ui::clicked(&mut cad, f, (o + d * t).as_dvec3());
        }
        return;
    }
    if buttons.just_pressed(MouseButton::Left) {
        cad.pick_point = match hit {
            Some(Sel::Face(_)) => crate::view::pick_face(&cad, &vi, cur).map(|(_, t)| {
                let (o, d) = vi.ray(cur);
                (o + d * t).as_dvec3()
            }),
            _ => None,
        };
    }
    // A 3D sketch takes the mouse: its tools, picks and drags.
    if crate::sketch3d::active(&cad) {
        let k = layout.keyboard_free.then_some(&*keys);
        crate::sketch3d::input(&mut cad, &vi, cur, &buttons, k, hit);
        return;
    }
    // In an assembly: a flat face of another component.
    let other = crate::view::ghost_face_meant(&cad, &vi, cur, hit);
    // Lit where a click would take it.
    let takes = other.filter(|_| waiting || cad.pm.is_none() || commands::awaits_sketch(&cad).is_some());
    let hot = takes.and_then(|(f, ..)| Some(cad.ghost.as_ref()?.faces.get(f)?.edges.clone())).unwrap_or_default();
    if cad.ghost_hot != hot {
        cad.ghost_hot = hot;
    }
    if buttons.just_pressed(MouseButton::Left) {
        cad.ghost_face = None;
        if let Some((f, c, n)) = other {
            if cad.awaiting_sketch_plane {
                commands::sketch_on_other(&mut cad, c, n, AfterSketch::None);
                return;
            }
            // Extrude or revolve waiting for a sketch: on that face.
            if let Some(cmd) = commands::awaits_sketch(&cad) {
                cad.pm = None;
                commands::sketch_on_other(&mut cad, c, n, AfterSketch::Command(cmd));
                return;
            }
            if cad.pm.is_none() {
                cad.selection.clear();
                cad.ghost_face = Some((f, c, n));
                cad.set_status("A face of another component: Sketch, Extruded Boss/Base or Revolved Boss/Base starts a sketch on it.");
                return;
            }
        }
        let Some(h) = hit else {
            if cad.eval.measure {
                cad.eval.points.clear();
            }
            if cad.pm.is_none() && (!additive || cad.eval.measure) {
                cad.selection.clear();
            }
            return;
        };
        if cad.awaiting_sketch_plane {
            if let Some(p) = commands::sel_to_plane(&cad, &h) {
                commands::plane_picked(&mut cad, p);
            }
            return;
        }
        if let Sel::Edge(e) = h {
            // Which end of the edge is meant, for Up To Vertex. A vertex
            // only when the pointer is on it (about as near as an edge is
            // picked): short edges, such as those of gear teeth, are not all
            // vertices.
            let ends = cad.out.edges.get(e).map(|e| e.edge_ref());
            if let Some(r) = ends {
                let start = vi.to_screen_d(r.a).distance(cur) <= vi.to_screen_d(r.b).distance(cur);
                cad.pick_spot = if start { mendy_document::sketch::EdgeSpot::Start } else { mendy_document::sketch::EdgeSpot::End };
            }
            cad.pick_vertex = cad.out.edges.get(e).and_then(|e| crate::view::edge_spots(e).into_iter().filter(|(k, _)| *k != mendy_document::sketch::EdgeSpot::Mid).map(|(k, p)| (k, vi.to_screen_d(p).distance(cur))).filter(|x| x.1 < 7.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0));
        }
        if let (true, true, Sel::Edge(e)) = (cad.eval.measure, cad.pm.is_none(), h) {
            // The end of an edge: measure the vertex.
            let ends = cad.out.edges.get(e).map(|e| e.edge_ref());
            let hit = ends.and_then(|r| [r.a, r.b].into_iter().find(|p| vi.to_screen_d(*p).distance(cur) < 8.0));
            if let Some(p) = hit {
                let pts = &mut cad.eval.points;
                match pts.iter().position(|x| x.distance(p) < 1e-9) {
                    Some(i) => {
                        pts.remove(i);
                    }
                    None => {
                        pts.truncate(1);
                        pts.push(p);
                    }
                }
                return;
            }
        }
        if cad.pm.is_some() {
            commands::pm_pick(&mut cad, h);
            return;
        }
        cad.toggle_select(h, additive);
    }
    if buttons.just_pressed(MouseButton::Right) && !assembly {
        cad.menu_faces = crate::view::faces_under(&cad, &vi, cur);
        cad.context_ghost = other;
        cad.context_menu = Some((cur, if other.is_some() { None } else { hit }));
    }
}

/// Drag a trim plane of the Flex command. Returns true while it has the mouse.
fn drag_trim(cad: &mut Cad, vi: &ViewInfo, cur: Vec2, buttons: &ButtonInput<MouseButton>) -> bool {
    cad.flex_hot = None;
    let handles = cad.flex_handles();
    if handles.is_empty() || !buttons.pressed(MouseButton::Left) {
        // The model follows once it is let go.
        if cad.flex_drag.take().is_some() {
            if let Some(pm) = &mut cad.pm {
                pm.preview_dirty = true;
            }
        }
    }
    let along = |(base, dir, _): &(DVec3, DVec3, f64)| {
        let o = vi.to_screen_d(*base);
        let per = vi.to_screen_d(*base + *dir) - o;
        (per.length_squared() > 1e-6).then(|| ((cur - o).dot(per) / per.length_squared()) as f64)
    };
    if cad.flex_drag.is_none() {
        for (i, h) in handles.iter().enumerate() {
            let at = vi.to_screen_d(h.0 + h.1 * h.2);
            let tip = at + (vi.to_screen_d(h.0 + h.1 * (h.2 + 1.0)) - at).normalize_or_zero() * 14.0;
            if vi.over_viewport && (at.distance(cur) < 10.0 * vi.reach.max(1.0) || tip.distance(cur) < 12.0 * vi.reach.max(1.0)) {
                cad.flex_hot = Some(i);
                if let (true, Some(t)) = (buttons.just_pressed(MouseButton::Left), along(h)) {
                    cad.flex_drag = Some((i, t - h.2));
                }
            }
        }
    }
    let Some((i, grab)) = cad.flex_drag else { return cad.flex_hot.is_some() };
    let (Some(h), Some(r)) = (handles.get(i), cad.flexing().copied()) else { return true };
    let Some(t) = along(h) else { return true };
    if let Some(FeatureKind::Extra(mendy_document::extra::Extra::Flex { trim1, trim2, .. })) = cad.pm.as_mut().map(|p| &mut p.draft) {
        let (mine, other) = if i == 0 { (trim1, *trim2) } else { (trim2, *trim1) };
        *mine = ((t - grab) * 2.0).round().max(0.0).min(((r.to - r.from - other) * 2.0 - 1.0).floor().max(0.0)) / 2.0;
    }
    true
}

/// Drag the arrow of the Extrude command. Returns true while it has the mouse.
fn drag_handle(cad: &mut Cad, vi: &ViewInfo, cur: Vec2, buttons: &ButtonInput<MouseButton>) -> bool {
    cad.handle_hot = false;
    let Some((base, dir, depth)) = cad.extrude_handle() else {
        cad.handle_drag = None;
        return false;
    };
    let origin = vi.to_screen_d(base);
    // Screen movement per mm of depth.
    let per_mm = vi.to_screen_d(base + dir) - origin;
    let len2 = per_mm.length_squared();
    if len2 < 1e-6 {
        cad.handle_drag = None;
        return false;
    }
    let at = ((cur - origin).dot(per_mm) / len2) as f64;
    let tip = origin + per_mm * depth as f32;
    let near = vi.over_viewport && tip.distance(cur) < 14.0 * vi.reach.max(1.0);
    if buttons.just_pressed(MouseButton::Left) && near {
        cad.handle_drag = Some(at - depth);
    }
    if !buttons.pressed(MouseButton::Left) {
        cad.handle_drag = None;
    }
    cad.handle_hot = near || cad.handle_drag.is_some();
    let Some(grab) = cad.handle_drag else { return near };
    let wanted = ((at - grab) * 2.0).round() / 2.0;
    if let Some(pm) = &mut cad.pm {
        if let FeatureKind::Extrude { params, .. } = &mut pm.draft {
            if wanted.abs() >= 0.5 && (wanted - params.depth).abs() > 1e-9 {
                // Through the sketch plane: the other direction.
                if wanted < 0.0 && params.end == EndCondition::Blind {
                    params.reverse = !params.reverse;
                    cad.handle_drag = Some(-grab);
                }
                params.depth = wanted.abs();
                pm.preview_dirty = true;
            }
        }
    }
    true
}


#[rustfmt::skip]
const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA, KeyCode::KeyB, KeyCode::KeyC, KeyCode::KeyD, KeyCode::KeyE, KeyCode::KeyF, KeyCode::KeyG, KeyCode::KeyH, KeyCode::KeyI,
    KeyCode::KeyJ, KeyCode::KeyK, KeyCode::KeyL, KeyCode::KeyM, KeyCode::KeyN, KeyCode::KeyO, KeyCode::KeyP, KeyCode::KeyQ, KeyCode::KeyR,
    KeyCode::KeyS, KeyCode::KeyT, KeyCode::KeyU, KeyCode::KeyV, KeyCode::KeyW, KeyCode::KeyX, KeyCode::KeyY, KeyCode::KeyZ,
];

/// With Num Lock off, the keys of the number pad are Delete, the arrows and
/// so on, and its Enter is always Enter: they work as those keys do.
pub fn keypad(mut events: MessageReader<bevy::input::keyboard::KeyboardInput>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    use bevy::input::keyboard::Key;
    for e in events.read() {
        // Letters are those printed on the keys, on every keyboard: a German
        // Ctrl+Z is not where an American one is.
        if let Key::Character(c) = &e.logical_key
            && let [c @ (b'a'..=b'z' | b'A'..=b'Z')] = c.as_bytes()
            && LETTERS[(c.to_ascii_lowercase() - b'a') as usize] != e.key_code
        {
            let meant = LETTERS[(c.to_ascii_lowercase() - b'a') as usize];
            if e.state.is_pressed() {
                keys.reset(e.key_code);
                keys.press(meant);
            } else {
                keys.release(meant);
            }
            continue;
        }
        let meant = match (e.key_code, &e.logical_key) {
            (KeyCode::NumpadDecimal, Key::Delete) => KeyCode::Delete,
            (KeyCode::NumpadEnter, _) => KeyCode::Enter,
            (KeyCode::Numpad4, Key::ArrowLeft) => KeyCode::ArrowLeft,
            (KeyCode::Numpad6, Key::ArrowRight) => KeyCode::ArrowRight,
            (KeyCode::Numpad8, Key::ArrowUp) => KeyCode::ArrowUp,
            (KeyCode::Numpad2, Key::ArrowDown) => KeyCode::ArrowDown,
            // Let go after Num Lock was changed.
            (k, _) if !e.state.is_pressed() => match k {
                KeyCode::NumpadDecimal => KeyCode::Delete,
                KeyCode::Numpad4 => KeyCode::ArrowLeft,
                KeyCode::Numpad6 => KeyCode::ArrowRight,
                KeyCode::Numpad8 => KeyCode::ArrowUp,
                KeyCode::Numpad2 => KeyCode::ArrowDown,
                _ => continue,
            },
            _ => continue,
        };
        if e.state.is_pressed() {
            keys.press(meant);
        } else {
            keys.release(meant);
        }
    }
}

/// What the keys do (`shortcuts` tells which keys).
#[allow(clippy::too_many_arguments)]
pub fn shortcuts(mut cad: ResMut<Cad>, keys: Res<ButtonInput<KeyCode>>, layout: Res<UiLayout>, vi: Res<ViewInfo>, mut kernel: NonSendMut<KernelRes>) {
    // A font file was added: text in that font is built anew.
    if !cad.lent && !cad.in_drawing && crate::font_pick::take_changed() {
        kernel.0 = mendy_kernel::Kernel::new();
        if let Some(a) = &mut cad.asm {
            a.forget_shapes();
        }
        cad.needs_rebuild = true;
    }
    // Drawings have their own; nothing while the model is built elsewhere.
    if !layout.keyboard_free || cad.in_drawing || cad.lent {
        return;
    }
    use crate::shortcuts::Do;
    let hit = |d: Do| crate::shortcuts::hit(&keys, d);
    if cad.home {
        if hit(Do::Open) {
            commands::open_doc(&mut cad);
        } else if hit(Do::New) {
            commands::new_doc(&mut cad);
        }
        return;
    }
    let modify_open = cad.sketch.as_ref().is_some_and(|s| s.modify.is_some());
    if modify_open {
        return;
    }
    // The open 3D sketch undoes its own steps (see `sketch3d`).
    let own = crate::sketch3d::active(&cad);
    if hit(Do::Undo) && !own {
        cad.undo();
    }
    if hit(Do::Redo) && !own {
        cad.redo();
    }
    if hit(Do::Save) {
        commands::save_doc(&mut cad, false);
    }
    if hit(Do::SaveAs) {
        commands::save_doc(&mut cad, true);
    }
    // Copy and paste features (a sketch has its own, see `sketch_mode`).
    if cad.sketch.is_none() && cad.pm.is_none() && !cad.in_assembly() && !own {
        if hit(Do::Copy) {
            commands::copy_features(&mut cad);
        }
        if hit(Do::Paste) {
            commands::paste_features(&mut cad);
        }
    } else if cad.sketch.is_some() && cad.pm.is_none() && !own && hit(Do::Paste) {
        // A copied sketch's lines and curves into the open sketch.
        commands::paste_features(&mut cad);
    } else if cad.sketch.is_some() && cad.pm.is_none() && !own && hit(Do::Copy) {
        commands::copy_entities(&mut cad);
    } else if cad.sketch.is_some() && cad.pm.is_none() && !own && hit(Do::SelectAll) {
        commands::select_entities(&mut cad);
    }
    if hit(Do::Open) {
        commands::open_doc(&mut cad);
    }
    if hit(Do::Close) {
        commands::close_doc(&mut cad);
        return;
    }
    if hit(Do::New) {
        commands::new_doc(&mut cad);
    }
    // The next open document (SolidWorks: Ctrl+Tab).
    let n = crate::tabs::count(&cad);
    if hit(Do::NextDocument) && n > 1 {
        cad.tab_req = Some((cad.tab_at + 1) % n);
    }
    let force = hit(Do::ForceRebuild);
    if hit(Do::Rebuild) || force {
        if force {
            kernel.0 = mendy_kernel::Kernel::new();
            if let Some(a) = &mut cad.asm {
                a.forget_shapes();
            }
        }
        // Parts saved elsewhere since come into the assembly.
        crate::assembly::reload_parts(&mut cad);
        cad.needs_rebuild = true;
        if let Some(pm) = &mut cad.pm {
            pm.preview_dirty = true;
        }
    }
    let views = [
        (Do::Front, StdView::Front),
        (Do::Back, StdView::Back),
        (Do::Left, StdView::Left),
        (Do::Right, StdView::Right),
        (Do::Top, StdView::Top),
        (Do::Bottom, StdView::Bottom),
        (Do::Isometric, StdView::Isometric),
    ];
    for (d, v) in views {
        if hit(d) {
            cad.view_requests.push(ViewRequest::Std(v));
        }
    }
    if hit(Do::ViewSelector) {
        let open = crate::view_selector::shown(&cad);
        crate::view_selector::close(&mut cad);
        cad.view_selector = !open;
    }
    if hit(Do::NormalTo) {
        if let Some(f) = normal_to_target(&cad) {
            cad.view_requests.push(ViewRequest::NormalToggle(f));
        }
    }
    if hit(Do::ZoomFit) {
        cad.view_requests.push(ViewRequest::Fit);
    }
    // The Selection Filter: F5 shows it; X, E and V filter faces, edges and vertices.
    if hit(Do::Filter) {
        cad.filter.toggle();
    }
    if cad.sketch.is_none() && !cad.in_assembly() {
        let f = &mut cad.filter;
        for (d, on) in [(Do::FilterFaces, &mut f.faces), (Do::FilterEdges, &mut f.edges), (Do::FilterVertices, &mut f.vertices)] {
            if hit(d) {
                *on = !*on;
            }
        }
    }
    if hit(Do::Orientation) {
        let open = cad.orientation_popup || cad.view_selector;
        crate::view_selector::close(&mut cad);
        cad.orientation_popup = !open;
    }
    // Z zooms out, Shift+Z zooms in (SolidWorks).
    if hit(Do::ZoomOut) {
        cad.zoom_step = 1.25;
    }
    if hit(Do::ZoomIn) {
        cad.zoom_step = 0.8;
    }
    // The keys below do nothing with Ctrl.
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) && !hit(Do::ShortcutBar) {
        return;
    }
    let assembly = cad.in_assembly();
    if hit(Do::ShortcutBar) && !assembly {
        cad.shortcut_bar = if cad.shortcut_bar.is_some() { None } else { vi.cursor };
    }
    if (cad.sim.edit.is_some() || cad.cam.edit.is_some()) && !assembly {
        // A fixture or load is open: Enter and Esc are for it (`sim::frame`).
        return;
    }
    if keys.just_pressed(KeyCode::Enter) && !assembly && cad.pm.is_none() && cad.sketch.is_none() {
        if let Some(c) = cad.last_command {
            commands::start_command(&mut cad, c);
        }
    }
    if keys.just_pressed(KeyCode::Escape) && (cad.orientation_popup || cad.view_selector) {
        crate::view_selector::close(&mut cad);
        return;
    }
    if keys.just_pressed(KeyCode::Escape) && crate::assembly::showing_hidden(&cad) {
        crate::assembly::exit_show_hidden(&mut cad);
        return;
    }
    // An open assembly command sees to its own.
    // The 3D sketch: Esc ends a chain or picks Select; Exit Sketch closes it.
    if keys.just_pressed(KeyCode::Escape) && !cad.asm.as_ref().is_some_and(|a| a.busy()) && cad.sketch.is_none() && !crate::sketch3d::active(&cad) {
        if cad.pm.is_some() {
            commands::cancel_pm(&mut cad);
        } else if cad.awaiting_sketch_plane {
            cad.awaiting_sketch_plane = false;
            cad.replane = None;
            cad.set_status("");
        } else {
            cad.selection.clear();
            cad.shortcut_bar = None;
            cad.context_menu = None;
        }
    }
    let busy = cad.asm.as_ref().is_some_and(|a| a.busy());
    if keys.just_pressed(KeyCode::Delete) && assembly {
        if !busy {
            crate::assembly::delete_selected(&mut cad);
        }
    } else if keys.just_pressed(KeyCode::Delete) && cad.sketch.is_none() && cad.pm.is_none() {
        if cad.confirm_delete.is_none() {
            crate::ui::delete_selected_features(&mut cad);
        }
    }
}

/// Plane / face to look at for Normal To.
pub fn normal_to_target(cad: &Cad) -> Option<Frame> {
    if let Some(s) = &cad.sketch {
        return Some(s.frame);
    }
    for s in &cad.selection {
        match s {
            Sel::Face(f) => {
                let fi = cad.out.faces.get(*f)?;
                if fi.planar {
                    return Some(fi.frame());
                }
            }
            Sel::Plane(p) => return Some(p.frame()),
            Sel::CompPlane(c, p) => return cad.asm.as_ref()?.plane_frame(*c, *p),
            Sel::Feature(id) => {
                if let Some(f) = cad.out.frames.get(id) {
                    return Some(*f);
                }
            }
            _ => {}
        }
    }
    None
}

/// Execute queued view changes (Normal To, standard views, fit, previous).
pub fn apply_view_requests(mut cad: ResMut<Cad>, layout: Res<UiLayout>, mut q: Query<&mut CadCamera>) {
    let Ok(mut cam) = q.single_mut() else { return };
    if cad.zoom_step != 1.0 {
        let f = cad.zoom_step;
        cad.zoom_step = 1.0;
        let (t, r, s) = (cam.target, cam.rot, cam.scale * f);
        cam.animate_to(t, r, s);
    }
    // A view can only be fitted to a model that has been built.
    // Nor to a window that has no room for it yet: it waits until there is.
    if cad.needs_rebuild || layout.viewport.width() < 2.0 || layout.viewport.height() < 2.0 {
        return;
    }
    let reqs = std::mem::take(&mut cad.view_requests);
    let asked = std::mem::take(&mut cad.ai.views);
    // (Fit comes by itself too, as when a file is opened.)
    if reqs.iter().skip(asked).any(|r| !matches!(r, ViewRequest::Fit | ViewRequest::NormalTo(_))) {
        cam.hand = cam.hand.wrapping_add(1);
    }
    if let Some((t, r, s)) = cad.ai.view.take() {
        cam.glide_to(t, r, s);
    }
    for r in reqs {
        match r {
            ViewRequest::NormalTo(f) | ViewRequest::NormalToggle(f) => {
                let mut n = f.normal().as_vec3();
                let up = f.y.as_vec3();
                let mut rot = normal_to(n, up);
                // Where the view is, or is on its way to.
                let now = cam.anim.as_ref().map_or(cam.rot, |a| a.to.1);
                if matches!(r, ViewRequest::NormalToggle(_)) && now.dot(rot).abs() > 0.99999 {
                    n = -n;
                    rot = normal_to(n, up);
                }
                // Keep the sketch centered on what's there.
                let (target, scale) = scene_fit(&cad, rot, layout.viewport.size()).unwrap_or((cam.target, cam.scale));
                let _ = target;
                let o = f.origin.as_vec3();
                // Project current target onto the plane so the view does not jump.
                let t = cam.target - n * (cam.target - o).dot(n);
                let cs = cam.scale;
                cam.animate_to(if cad.out.bbox.is_some() { target } else { t }, rot, scale.max(cs * 0.2).min(cs * 5.0));
            }
            ViewRequest::Std(_) | ViewRequest::From(_) => {
                let rot = match r {
                    ViewRequest::Std(v) => v.rotation(),
                    ViewRequest::From(d) => crate::camera::from_side(d),
                    _ => continue,
                };
                let (t, s) = scene_fit(&cad, rot, layout.viewport.size()).unwrap_or((Vec3::ZERO, 0.25));
                cam.animate_to(t, rot, s);
            }
            ViewRequest::Fit => {
                // As the view turns to, if it is turning: a request before
                // this one may have turned it in the same frame.
                let rot = cam.anim.as_ref().map_or(cam.rot, |a| a.to.1);
                if let Some((t, s)) = scene_fit(&cad, rot, layout.viewport.size()) {
                    cam.animate_to(t, rot, s);
                }
            }
            ViewRequest::Spot(p, wide) => {
                let (rot, size) = (cam.anim.as_ref().map_or(cam.rot, |a| a.to.1), layout.viewport.size().min_element().max(1.0));
                cam.animate_to(p.as_vec3(), rot, wide as f32 / size);
            }
            ViewRequest::Saved(t, r, s) => cam.animate_to(t, r, s),
            ViewRequest::Previous => {
                if let Some((t, r, s)) = cam.previous.pop() {
                    // Only views that could be drawn are kept in there.
                    cam.anim = Some(crate::camera::ViewAnim { from: (cam.target, cam.rot, cam.scale), to: (t, r, s), t: 0.0 });
                }
            }
        }
    }
}

/// The box around the bodies that are shown.
fn shown_box(cad: &Cad) -> Option<(DVec3, DVec3)> {
    let m = &cad.out.mesh;
    let mut found: Option<(DVec3, DVec3)> = None;
    for (t, tri) in m.indices.chunks(3).enumerate() {
        let shown = m.tri_face.get(t).and_then(|f| cad.out.faces.get(*f)).is_some_and(|f| !cad.hidden.get(f.solid).copied().unwrap_or(false));
        if !shown {
            continue;
        }
        for i in tri {
            let p = m.positions[*i as usize];
            let p = DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
            found = Some(found.map_or((p, p), |(a, b)| (a.min(p), b.max(p))));
        }
    }
    found
}

/// The box around what is drawn in a sketch. `part`: there is a part as well,
/// which the centerlines from the origin, and what stands for the model and
/// its planes in the sketch, must not draw the view away from.
fn drawn_box(s: &mendy_document::sketch::Sketch, part: bool) -> Option<(DVec2, DVec2)> {
    use mendy_document::sketch::EntityKind;
    let around = |lines: bool| {
        s.live_entities()
            .filter(|(_, e)| e.reference.is_none() && e.plane.is_none() && (lines || !e.construction))
            .flat_map(|(i, e)| if let EntityKind::Point { p } = e.kind { vec![s.p(p)] } else { mendy_document::sketch_ops::entity_samples(s, i) })
            .fold(None, |b: Option<(DVec2, DVec2)>, p| Some(b.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p)))))
    };
    around(false).or_else(|| if part { None } else { around(true) })
}

pub(crate) fn scene_fit(cad: &Cad, rot: Quat, vp: Vec2) -> Option<(Vec3, f32)> {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    let mut any = false;
    // What is hidden is not fitted to (SolidWorks: Zoom to Fit).
    let bbox = if cad.hidden.contains(&true) { shown_box(cad) } else { cad.out.bbox };
    if let Some((a, b)) = usable_box(bbox) {
        lo = lo.min(a);
        hi = hi.max(b);
        any = true;
    }
    if let Some((a, b)) = usable_box(crate::assembly::plan_box(cad)) {
        lo = lo.min(a);
        hi = hi.max(b);
        any = true;
    }
    let part = any;
    for f in &cad.doc.features[..cad.doc.active_len()] {
        if let FeatureKind::Sketch { sketch, .. } = &f.kind {
            // Nor a sketch that is not drawn (one a feature has used up).
            let edited = cad.sketch.as_ref().is_some_and(|s| s.feature == f.id);
            if !edited && !crate::extra_ui::sketch_shown(cad, f.id) {
                continue;
            }
            let Some(frame) = cad.out.frames.get(&f.id) else { continue };
            if let Some((a, b)) = drawn_box(sketch, part).filter(|(a, b)| a.is_finite() && b.is_finite()) {
                // While it is edited, its dimensions should show, too.
                let (mut a, mut b) = (a, b);
                if cad.sketch.as_ref().is_some_and(|s| s.feature == f.id) {
                    // One that was dragged far away must not shrink all the rest.
                    let (lo, hi) = (a - (b - a).max_element() * 0.6, b + (b - a).max_element() * 0.6);
                    for (_, c) in sketch.live_constraints().filter(|(_, c)| c.kind.is_dimension()) {
                        let l = c.label.clamp(lo, hi);
                        (a, b) = (a.min(l), b.max(l));
                    }
                }
                for p in [a, b, DVec2::new(a.x, b.y), DVec2::new(b.x, a.y)] {
                    let w = frame.to_world(p).as_vec3();
                    if !w.is_finite() {
                        continue;
                    }
                    lo = lo.min(w);
                    hi = hi.max(w);
                    any = true;
                }
            }
        }
    }
    if !any {
        lo = Vec3::splat(-60.0);
        hi = Vec3::splat(60.0);
    }
    Some(fit_scale(lo, hi, rot, vp))
}
