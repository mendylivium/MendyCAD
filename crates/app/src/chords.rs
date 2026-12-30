//! Shortcuts of a slow frame. When a frame takes long, Ctrl, the key and
//! both let go of again can all come with the next one: at its end Ctrl is up,
//! and Ctrl+S would be an S, or nothing. What was held as a key went down is
//! held here for that frame, for the shortcuts and for the text boxes.

use bevy::input::ButtonInput;
use bevy::input::keyboard::{KeyboardFocusLost, KeyboardInput};
use bevy::prelude::*;
use bevy_egui::input::ModifierKeysState;
use bevy_egui::{EguiInputSet, EguiPreUpdateSet};

const MODIFIERS: [KeyCode; 8] = [KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::ShiftLeft, KeyCode::ShiftRight, KeyCode::AltLeft, KeyCode::AltRight, KeyCode::SuperLeft, KeyCode::SuperRight];

#[derive(Resource, Default)]
pub struct Chords {
    /// Really down now.
    down: Vec<KeyCode>,
    /// Up again, but held for this frame.
    held: Vec<KeyCode>,
    /// What egui knew of them before.
    egui: Option<ModifierKeysState>,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Chords>()
        .add_systems(PreUpdate, hold.after(bevy::input::InputSystems).before(EguiInputSet::InitReading))
        .add_systems(PreUpdate, tell.after(EguiInputSet::InitReading).before(EguiInputSet::FocusContext))
        .add_systems(PreUpdate, untell.after(EguiPreUpdateSet::ProcessInput).before(EguiPreUpdateSet::BeginPass));
}

pub fn hold(mut events: MessageReader<KeyboardInput>, mut lost: MessageReader<KeyboardFocusLost>, mut keys: ResMut<ButtonInput<KeyCode>>, mut c: ResMut<Chords>) {
    let mut wanted: Vec<KeyCode> = vec![];
    for e in events.read() {
        if MODIFIERS.contains(&e.key_code) {
            c.down.retain(|k| *k != e.key_code);
            if e.state.is_pressed() {
                c.down.push(e.key_code);
            }
        } else if e.state.is_pressed() {
            wanted.extend(&c.down);
        }
    }
    if lost.read().count() > 0 {
        c.down.clear();
        wanted.clear();
    }
    for k in std::mem::take(&mut c.held) {
        if !c.down.contains(&k) {
            keys.release(k);
        }
    }
    for k in wanted {
        if !keys.pressed(k) {
            keys.press(k);
            c.held.push(k);
        }
    }
}

fn tell(mut c: ResMut<Chords>, mut m: ResMut<ModifierKeysState>) {
    if c.held.is_empty() {
        return;
    }
    c.egui = Some(*m);
    let on = |a, b| c.held.contains(&a) || c.held.contains(&b);
    m.ctrl |= on(KeyCode::ControlLeft, KeyCode::ControlRight);
    m.shift |= on(KeyCode::ShiftLeft, KeyCode::ShiftRight);
    m.alt |= on(KeyCode::AltLeft, KeyCode::AltRight);
    m.win |= on(KeyCode::SuperLeft, KeyCode::SuperRight);
}

fn untell(mut c: ResMut<Chords>, mut m: ResMut<ModifierKeysState>) {
    if let Some(was) = c.egui.take() {
        *m = was;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, keyboard_input_system};

    #[test]
    fn a_shortcut_of_one_long_frame_counts() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>().init_resource::<ButtonInput<Key>>().init_resource::<Chords>().add_message::<KeyboardInput>().add_message::<KeyboardFocusLost>();
        app.add_systems(Update, (keyboard_input_system, hold).chain());
        let send = |app: &mut App, k: KeyCode, down: bool| {
            let e = KeyboardInput { key_code: k, logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified), state: if down { ButtonState::Pressed } else { ButtonState::Released }, text: None, repeat: false, window: Entity::PLACEHOLDER };
            app.world_mut().write_message(e);
        };
        use crate::shortcuts::Do;
        let hit = |app: &App, d| crate::shortcuts::hit(app.world().resource::<ButtonInput<KeyCode>>(), d);
        let (ctrl, one) = (KeyCode::ControlLeft, KeyCode::Digit1);
        // All of it at once.
        for (k, d) in [(ctrl, true), (one, true), (one, false), (ctrl, false)] {
            send(&mut app, k, d);
        }
        app.update();
        assert!(hit(&app, Do::Front));
        app.update();
        assert!(!hit(&app, Do::Front) && !app.world().resource::<ButtonInput<KeyCode>>().pressed(ctrl));
        // Ctrl a frame before the rest, as on a Mac that was asleep.
        send(&mut app, ctrl, true);
        app.update();
        for (k, d) in [(one, true), (one, false), (ctrl, false)] {
            send(&mut app, k, d);
        }
        app.update();
        assert!(hit(&app, Do::Front));
        // Pressed anew right after: it stays down.
        send(&mut app, ctrl, true);
        app.update();
        app.update();
        assert!(app.world().resource::<ButtonInput<KeyCode>>().pressed(ctrl));
        send(&mut app, ctrl, false);
        app.update();
        // A key after Ctrl was let go of has nothing to do with it.
        for (k, d) in [(ctrl, true), (ctrl, false), (one, true)] {
            send(&mut app, k, d);
        }
        app.update();
        assert!(!hit(&app, Do::Front));
    }
}
