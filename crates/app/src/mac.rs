//! What is different on a Mac: Cmd does what Ctrl does elsewhere, files that
//! are opened come as a message instead of on the command line, the menu's
//! Quit asks about unsaved work, and two fingers turn the view.

/// This is a Mac.
pub const MAC: bool = cfg!(target_os = "macos");

/// The space the window's own three buttons take, at the left of the menu bar.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const BUTTONS: f32 = 70.0;

/// Keys as a Mac's user knows them: "Save (Cmd+S)". Those the system keeps
/// for itself stay with Ctrl, which works for all of them.
pub fn keys_in(text: &str) -> Option<String> {
    if !text.contains("Ctrl") {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("Ctrl") {
        let (before, from) = rest.split_at(i);
        out.push_str(before);
        let after = &from[4..];
        let taken = ["+Q", "+Tab", "+Space"].iter().any(|k| after.strip_prefix(k).is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric())));
        out.push_str(if taken { "Ctrl" } else { "Cmd" });
        rest = after;
    }
    out.push_str(rest);
    (out != text).then_some(out)
}

#[cfg(target_os = "macos")]
pub use here::*;

#[cfg(target_os = "macos")]
mod here {
    use std::ffi::{CStr, OsStr, c_char};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use bevy::input::gestures::{PinchGesture, RotationGesture};
    use bevy::prelude::*;
    use bevy::window::{PrimaryWindow, WindowCloseRequested};
    use objc2::ffi::class_addMethod;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{class, msg_send, sel};

    use crate::state::Cad;

    /// Files the Finder asked for.
    static FILES: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
    static QUIT: AtomicBool = AtomicBool::new(false);

    extern "C-unwind" fn open_urls(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject, urls: *mut AnyObject) {
        // SAFETY: AppKit gives an NSArray of NSURL, on the main thread; the
        // path is copied before the URL can go.
        unsafe {
            let n: usize = msg_send![urls, count];
            for i in 0..n {
                let url: *mut AnyObject = msg_send![urls, objectAtIndex: i];
                let file: bool = msg_send![url, isFileURL];
                if !file {
                    continue;
                }
                let path: *const c_char = msg_send![url, fileSystemRepresentation];
                if !path.is_null() {
                    let path = OsStr::from_bytes(CStr::from_ptr(path).to_bytes());
                    FILES.lock().unwrap_or_else(|e| e.into_inner()).push(path.into());
                }
            }
        }
        crate::platform::wake();
    }

    /// Quit, in the menu or the Dock: the window asks about unsaved work
    /// first, and then ends the program itself.
    extern "C-unwind" fn should_terminate(_this: *mut AnyObject, _cmd: Sel, _app: *mut AnyObject) -> usize {
        QUIT.store(true, Ordering::Relaxed);
        crate::platform::wake();
        0 // NSTerminateCancel
    }

    /// Once the event loop is made, and before it runs: the messages winit's
    /// delegate does not know.
    fn listen() {
        let Some(class) = AnyClass::get(c"WinitApplicationDelegate") else { return };
        // SAFETY: the functions take what these messages carry, as the type
        // strings say; the delegate is kept by the event loop.
        unsafe {
            let open: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) = open_urls;
            let quit: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize = should_terminate;
            let class = class as *const AnyClass as *mut AnyClass;
            class_addMethod(class, sel!(application:openURLs:), std::mem::transmute::<_, Imp>(open), c"v@:@@".as_ptr());
            class_addMethod(class, sel!(applicationShouldTerminate:), std::mem::transmute::<_, Imp>(quit), c"Q@:@".as_ptr());
            // Given again, so that what it answers to is looked at anew.
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let delegate: *mut AnyObject = msg_send![app, delegate];
            if !delegate.is_null() {
                let none: *mut AnyObject = std::ptr::null_mut();
                let _: () = msg_send![app, setDelegate: none];
                let _: () = msg_send![app, setDelegate: delegate];
            }
        }
    }

    pub fn plugin(app: &mut App) {
        // (The window's plugin has made the event loop by now.)
        listen();
        app.add_systems(PreUpdate, keys.after(bevy::input::InputSystems).before(crate::tablet::keys))
            .add_systems(Update, asked)
            .add_systems(Update, fingers.before(crate::camera::navigate));
    }

    fn asked(mut cad: ResMut<Cad>, window: Query<Entity, With<PrimaryWindow>>, splash: Res<crate::splash::Splash>, mut close: MessageWriter<WindowCloseRequested>) {
        if QUIT.swap(false, Ordering::Relaxed)
            && let Ok(window) = window.single()
        {
            close.write(WindowCloseRequested { window });
        }
        if splash.stage != crate::splash::Stage::Done || cad.loading.is_some() || cad.open_next.is_some() {
            return;
        }
        let next = {
            let mut files = FILES.lock().unwrap_or_else(|e| e.into_inner());
            (!files.is_empty()).then(|| files.remove(0))
        };
        if next.is_some() {
            cad.open_next = next;
        }
    }

    /// Cmd holds Ctrl down, and the key above Return, which a Mac calls
    /// delete, is Delete as well (text boxes do not ask here).
    fn keys(mut keys: ResMut<ButtonInput<KeyCode>>, mut held: Local<bool>) {
        // (Also when it was let go of within the same frame: a long one must
        // not lose a shortcut.)
        let either = [KeyCode::SuperLeft, KeyCode::SuperRight];
        let cmd = keys.any_pressed(either) || keys.any_just_pressed(either);
        if cmd {
            keys.press(KeyCode::ControlLeft);
            *held = true;
        } else if std::mem::take(&mut *held) {
            keys.release(KeyCode::ControlLeft);
        }
        if keys.just_pressed(KeyCode::Backspace) {
            keys.press(KeyCode::Delete);
        } else if keys.just_released(KeyCode::Backspace) {
            keys.release(KeyCode::Delete);
        }
    }

    /// Pinching zooms and twisting rolls. (Two fingers moving are in `navigate`.)
    fn fingers(
        mut pinch: MessageReader<PinchGesture>,
        mut twist: MessageReader<RotationGesture>,
        layout: Res<crate::ui::UiLayout>,
        window: Single<&Window, With<PrimaryWindow>>,
        mut q: Query<&mut crate::camera::CadCamera>,
        mut redraw: MessageWriter<bevy::window::RequestRedraw>,
    ) {
        let grown: f32 = pinch.read().map(|p| p.0).sum();
        let turned: f32 = twist.read().map(|t| t.0).sum();
        let cursor = window.cursor_position();
        if (grown == 0.0 && turned == 0.0) || layout.pointer_over_ui || !cursor.is_some_and(|c| layout.viewport.contains(c)) {
            return;
        }
        let Ok(mut cam) = q.single_mut() else { return };
        cam.anim = None;
        if grown != 0.0 {
            let scale = cam.scale / (1.0 + grown).clamp(0.5, 2.0);
            cam.zoom_to(scale, cursor.filter(|_| crate::prefs::get().zoom_to_cursor).map(|c| c - layout.viewport.center()));
        }
        if turned != 0.0 {
            cam.rot = (Quat::from_axis_angle(cam.forward(), turned.to_radians()) * cam.rot).normalize();
        }
        redraw.write(bevy::window::RequestRedraw);
    }

    /// Memory of the computer, in bytes.
    pub fn memory() -> Option<u64> {
        unsafe extern "C" {
            fn sysctlbyname(name: *const c_char, old: *mut u64, old_len: *mut usize, new: *const u8, new_len: usize) -> i32;
        }
        let (mut bytes, mut len) = (0u64, 8usize);
        // SAFETY: hw.memsize is a number of eight bytes, and there is room for it.
        let r = unsafe { sysctlbyname(c"hw.memsize".as_ptr(), &mut bytes, &mut len, std::ptr::null(), 0) };
        (r == 0 && len == 8).then_some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_named_as_on_a_mac() {
        assert_eq!(keys_in("Save (Ctrl+S)").as_deref(), Some("Save (Cmd+S)"));
        assert_eq!(keys_in("Ctrl+Shift+S, or Ctrl-click").as_deref(), Some("Cmd+Shift+S, or Cmd-click"));
        // Quit, the switcher and Spotlight are the system's.
        assert_eq!(keys_in("Force Rebuild (Ctrl+Q)"), None);
        assert_eq!(keys_in("Ctrl+Tab, Ctrl+T").as_deref(), Some("Ctrl+Tab, Cmd+T"));
        assert_eq!(keys_in("Extrude"), None);
    }
}
