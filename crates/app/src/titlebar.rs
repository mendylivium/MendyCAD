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
        TitleBar { maximized, action: None }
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

/// Fill the rest of the menu bar: title, free space to drag, window buttons.
pub fn controls(ui: &mut egui::Ui, bar: &mut TitleBar, title: &str) {
    const W: f32 = 44.0;
    let web = crate::platform::WEB;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(if web { 0.0 } else { 3.0 * W }), 22.0), egui::Sense::hover());
    if web {
        // The browser has its own window buttons.
        // The browser version is still being tried out.
        let at = rect.right_center() - vec2(4.0, 0.0);
        let beta = ui.painter_at(rect).text(at, egui::Align2::RIGHT_CENTER, "BETA", FontId::proportional(10.5), Color32::from_rgb(178, 92, 0));
        ui.painter_at(rect).text(at - vec2(beta.width() + 8.0, 0.0), egui::Align2::RIGHT_CENTER, title, FontId::proportional(12.5), Color32::from_rgb(60, 60, 60));
        return;
    }
    // Out to the edges of the panel, past its margins.
    let full = egui::Rect::from_min_max(rect.min - vec2(0.0, 2.0), pos2(rect.right() + 6.0, rect.bottom() + 2.0));
    let free = egui::Rect::from_min_max(full.min, pos2(full.right() - 3.0 * W, full.bottom()));
    let ink = Color32::from_rgb(60, 60, 60);
    if free.is_positive() {
        drag_area(ui, bar, free, "titlebar_drag");
        ui.painter_at(free).text(free.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, title, FontId::proportional(12.5), ink);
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
    if bar.maximized || crate::platform::WEB {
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
