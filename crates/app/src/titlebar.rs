//! Our own title bar: the window has no native one, so the menu bar carries
//! the window buttons and moves the window, and its edges resize it.

use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::mouse::MouseButtonInput;
use bevy::math::CompassOctant;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};
use bevy_egui::egui::{self, Color32, FontId, Stroke, pos2, vec2};

pub enum Action {
    Move,
    Resize(CompassOctant),
    Minimize,
    Maximize,
    Close,
}

/// What the user asked the window to do this frame.
#[derive(Default)]
pub struct TitleBar {
    pub maximized: bool,
    /// All of the screen, as the green button of a Mac makes it.
    pub fullscreen: bool,
    pub action: Option<Action>,
}

#[derive(SystemParam)]
pub struct WindowControl<'w, 's> {
    window: Query<'w, 's, (Entity, &'static mut Window), With<PrimaryWindow>>,
    buttons: MessageWriter<'w, MouseButtonInput>,
    events: MessageWriter<'w, WindowEvent>,
}

impl WindowControl<'_, '_> {
    pub fn begin(&self) -> TitleBar {
        let maximized = self.window.single().is_ok_and(|(e, _)| bevy::winit::WINIT_WINDOWS.with(|w| w.try_borrow().is_ok_and(|w| w.get_window(e).is_some_and(|w| w.is_maximized()))));
        let fullscreen = crate::mac::MAC && self.window.single().is_ok_and(|(e, _)| bevy::winit::WINIT_WINDOWS.with(|w| w.try_borrow().is_ok_and(|w| w.get_window(e).is_some_and(|w| w.fullscreen().is_some()))));
        TitleBar { maximized, fullscreen, action: None }
    }

    /// Carry out the action; true when the window should close.
    pub fn finish(&mut self, bar: TitleBar) -> bool {
        let Some(action) = bar.action else { return false };
        if matches!(action, Action::Close) {
            return true;
        }
        let Ok((entity, mut window)) = self.window.single_mut() else { return false };
        let mut released = false;
        match action {
            Action::Move => {
                window.start_drag_move();
                released = true;
            }
            Action::Resize(dir) => {
                window.start_drag_resize(dir);
                released = true;
            }
            Action::Minimize => window.set_minimized(true),
            Action::Maximize => window.set_maximized(!bar.maximized),
            Action::Close => {}
        }
        if released {
            // The system takes over the mouse and may keep the release to
            // itself, which would leave the button stuck down.
            let up = MouseButtonInput { button: MouseButton::Left, state: ButtonState::Released, window: entity };
            self.buttons.write(up);
            self.events.write(WindowEvent::MouseButtonInput(up));
        }
        false
    }
}

/// Give the window its icon, once it exists. (Wayland takes the icon from
/// the desktop entry instead.)
#[cfg(not(target_arch = "wasm32"))]
pub fn window_icon(_main_thread: bevy::ecs::system::NonSendMarker, mut done: Local<bool>, window: Query<Entity, With<PrimaryWindow>>) {
    let Ok(entity) = window.single() else { return };
    if *done {
        return;
    }
    bevy::winit::WINIT_WINDOWS.with(|all| {
        let Ok(all) = all.try_borrow() else { return };
        let Some(w) = all.get_window(entity) else { return };
        *done = true;
        let Some((rgba, [width, height])) = crate::home::decode(include_bytes!("../assets/icon.png")) else { return };
        let Ok(icon) = winit::window::Icon::from_rgba(rgba, width as u32, height as u32) else { return };
        #[cfg(target_os = "windows")]
        winit::platform::windows::WindowExtWindows::set_taskbar_icon(&**w, Some(icon.clone()));
        w.set_window_icon(Some(icon));
    });
}

/// Fill the rest of the menu bar: the title in the middle, free space to
/// drag, Discord, Support, Search Commands and the like, and the window buttons.
pub fn controls(ui: &mut egui::Ui, bar: &mut TitleBar, cad: &mut crate::state::Cad, title: &str) {
    const W: f32 = 44.0;
    // Gap between the tools and the window buttons.
    const GAP: f32 = 16.0;
    let web = crate::platform::WEB;
    crate::search::frame();
    crate::search::set_mode(if cad.home { 0 } else if cad.in_drawing { 3 } else if cad.in_assembly() { 2 } else { 1 });
    menu_commands(cad);
    let mac = crate::mac::MAC;
    let buttons = if web { 46.0 } else if mac { 6.0 } else { 3.0 * W };
    let tools = crate::topbar::width(ui.available_width() - buttons - GAP);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(buttons + tools + GAP), 22.0), egui::Sense::hover());
    // Out to the edges of the panel, past its margins.
    let full = egui::Rect::from_min_max(rect.min - vec2(0.0, 2.0), pos2(rect.right() + 6.0, rect.bottom() + 2.0));
    let tools_at = egui::Rect::from_min_max(pos2(full.right() - buttons - GAP - tools, full.top()), pos2(full.right() - buttons - GAP, full.bottom()));
    // Support and Discord sit just left of Search Commands, when there is room.
    let mut left = tools_at.left();
    let mut links = vec![];
    for l in crate::donate::Link::ALL.into_iter().filter(|l| l.shown()) {
        let w = l.width(ui);
        let r = egui::Rect::from_min_size(pos2(left - if links.is_empty() { 8.0 } else { 2.0 } - w, rect.top()), vec2(w, rect.height()));
        if r.left() > rect.left() + 40.0 {
            left = r.left();
            links.push((l, r));
        }
    }
    let free = egui::Rect::from_min_max(full.min, pos2(left - 8.0, full.bottom()));
    let ink = Color32::from_rgb(60, 60, 60);
    if free.is_positive() {
        if !web {
            drag_area(ui, bar, free, "titlebar_drag");
        }
        // In the middle of the space between the AI button and these.
        let g = ui.painter().layout_no_wrap(title.to_string(), FontId::proportional(12.5), ink);
        let x = (free.center().x - g.size().x / 2.0).max(free.left() + 8.0);
        ui.painter_at(free).galley(pos2(x, free.center().y - g.size().y / 2.0), g, ink);
    }
    for (l, r) in links {
        crate::donate::button(ui, cad, l, r);
    }
    crate::topbar::tools(ui, cad, tools_at);
    if web || mac {
        // The browser has its own window buttons, and so has a Mac, at the left.
        return;
    }
    for i in 0..3 {
        let r = egui::Rect::from_min_size(pos2(full.right() - (3 - i) as f32 * W, full.top()), vec2(W, full.height()));
        let resp = ui.interact(r, egui::Id::new(("window_button", i)), egui::Sense::click());
        let p = ui.painter();
        let mut line = Stroke::new(1.2, ink);
        if resp.hovered() {
            p.rect_filled(r, 0.0, if i == 2 { Color32::from_rgb(232, 17, 35) } else { Color32::from_rgb(208, 212, 219) });
            if i == 2 {
                line.color = Color32::WHITE;
            }
        }
        let c = r.center();
        let square = |min: egui::Pos2, s: f32| {
            p.rect_stroke(egui::Rect::from_min_size(min, vec2(s, s)), 0.0, line, egui::StrokeKind::Middle);
        };
        match i {
            0 => {
                p.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], line);
            }
            1 if bar.maximized => {
                square(c + vec2(-5.0, -2.5), 7.5);
                p.add(egui::Shape::line(vec![c + vec2(-2.5, -2.5), c + vec2(-2.5, -5.0), c + vec2(5.0, -5.0), c + vec2(5.0, 2.5), c + vec2(2.5, 2.5)], line));
            }
            1 => square(c - vec2(5.0, 5.0), 10.0),
            _ => {
                p.line_segment([c - vec2(5.0, 5.0), c + vec2(5.0, 5.0)], line);
                p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], line);
            }
        }
        if resp.clicked() {
            bar.action = Some(match i {
                0 => Action::Minimize,
                1 => Action::Maximize,
                _ => Action::Close,
            });
        }
        resp.on_hover_text(match i {
            0 => "Minimize",
            1 if bar.maximized => "Restore Down",
            1 => "Maximize",
            _ => "Close",
        });
    }
}

/// Part of the bar that moves the window; double-click maximizes it.
pub fn drag_area(ui: &egui::Ui, bar: &mut TitleBar, rect: egui::Rect, id: &str) {
    if crate::platform::WEB {
        return;
    }
    let resp = ui.interact(rect, egui::Id::new(id), egui::Sense::click_and_drag());
    if resp.double_clicked() {
        bar.action = Some(Action::Maximize);
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        bar.action = Some(Action::Move);
    }
}

/// Thin border, and grips along the edges for resizing.
pub fn edges(ctx: &egui::Context, bar: &mut TitleBar) {
    use CompassOctant as O;
    use egui::CursorIcon as C;
    if bar.maximized || crate::platform::WEB || crate::mac::MAC {
        return;
    }
    let s = ctx.viewport_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("window_border"))).rect_stroke(s, 0.0, Stroke::new(1.0, Color32::from_rgb(150, 154, 162)), egui::StrokeKind::Inside);
    let (t, k) = (4.0, 10.0);
    let (l, r, u, d) = (s.left(), s.right(), s.top(), s.bottom());
    let grips = [
        (O::North, l + k, u, r - k, u + t, C::ResizeNorth),
        (O::South, l + k, d - t, r - k, d, C::ResizeSouth),
        (O::West, l, u + k, l + t, d - k, C::ResizeWest),
        (O::East, r - t, u + k, r, d - k, C::ResizeEast),
        (O::NorthWest, l, u, l + k, u + t, C::ResizeNorthWest),
        (O::NorthEast, r - k, u, r, u + t, C::ResizeNorthEast),
        (O::SouthWest, l, d - k, l + k, d, C::ResizeSouthWest),
        (O::SouthEast, r - k, d - k, r, d, C::ResizeSouthEast),
    ];
    for (i, (dir, x0, y0, x1, y1, icon)) in grips.into_iter().enumerate() {
        let rect = egui::Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
        if !rect.is_positive() {
            continue;
        }
        let resp = egui::Area::new(egui::Id::new(("window_grip", i))).fixed_pos(rect.min).constrain(false).order(egui::Order::Foreground).show(ctx, |ui| ui.allocate_exact_size(rect.size(), egui::Sense::drag()).1).inner;
        if resp.hovered() {
            ctx.set_cursor_icon(icon);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                bar.action = Some(Action::Resize(dir));
            }
        }
    }
}

/// Commands of the menus that Search Commands finds as well.
fn menu_commands(cad: &mut crate::state::Cad) {
    use crate::search::note;
    if cad.home {
        return;
    }
    if note(Some("Save As"), "Saves the document under another name.", None, true) {
        crate::commands::save_doc(cad, true);
    }
    if note(Some("Close"), "Closes the document (Ctrl+W).", None, true) {
        crate::commands::close_doc(cad);
    }
    if !cad.in_drawing && note(Some("Make Drawing"), "A drawing of this part or assembly, with its standard views.", None, true) {
        crate::drawing::make(cad);
    }
    if note(Some("Options"), "Units, graphics, colors and the like (Tools > Options).", None, true) {
        crate::prefs_ui::open(cad, crate::prefs_ui::Page::General);
    }
    if note(Some("Keyboard Shortcuts"), "The keys and mouse buttons (Help).", None, true) {
        cad.shortcuts = true;
    }
    if note(Some("About Mendy CAD"), "The version, and whether a newer one is out (Help).", None, true) {
        cad.about = true;
    }
}
