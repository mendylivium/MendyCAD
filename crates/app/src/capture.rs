//! Automation for the website's clips: the whole window filmed while it is
//! used, MENDY_CAPTURE=<file.mp4>. Filming starts when <file.mp4>.go is
//! there and ends when <file.mp4>.stop is. The pointer is drawn into the
//! picture (the system's own is not in it), and a caption read from
//! <file.mp4>.caption over the model.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy_egui::{EguiContexts, egui};

const FPS: f64 = 25.0;

static PICTURE: Mutex<Option<(u32, u32, Vec<u8>)>> = Mutex::new(None);

fn path() -> Option<PathBuf> {
    std::env::var_os("MENDY_CAPTURE").map(PathBuf::from)
}

fn beside(p: &std::path::Path, ext: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

#[derive(Default)]
pub struct Film {
    child: Option<std::process::Child>,
    size: (u32, u32),
    start: Option<Instant>,
    written: u64,
    asked: bool,
    done: bool,
}

/// Each frame: ask for a picture of the window, and put the last one into
/// the video as often as the clock says (a slow frame shows longer).
pub fn film(mut commands: Commands, mut f: Local<Film>, mut redraw: MessageWriter<bevy::window::RequestRedraw>) {
    let Some(out) = path() else { return };
    if f.done || !beside(&out, "go").exists() {
        return;
    }
    redraw.write(bevy::window::RequestRedraw);
    let picture = PICTURE.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((w, h, px)) = picture {
        f.asked = false;
        let (w2, h2) = (w / 2 * 2, h / 2 * 2);
        if f.child.is_none() {
            let child = std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w2}x{h2}"), "-r", &FPS.to_string(), "-i", "-", "-c:v", "libx264", "-preset", "veryfast", "-crf", "16", "-pix_fmt", "yuv420p"])
                .arg(&out)
                .stdin(std::process::Stdio::piped())
                .spawn();
            match child {
                Ok(c) => {
                    f.child = Some(c);
                    f.size = (w2, h2);
                    f.start = Some(Instant::now());
                }
                Err(e) => {
                    eprintln!("capture: {e}");
                    f.done = true;
                    return;
                }
            }
        }
        if (w2, h2) == f.size {
            let cut: Vec<u8> = (0..h2 as usize).flat_map(|y| px[y * w as usize * 3..(y * w as usize + w2 as usize) * 3].iter().copied()).collect();
            let due = (f.start.map_or(0.0, |s| s.elapsed().as_secs_f64()) * FPS) as u64 + 1;
            let mut written = f.written;
            if let Some(stdin) = f.child.as_mut().and_then(|c| c.stdin.as_mut()) {
                while written < due {
                    if stdin.write_all(&cut).is_err() {
                        break;
                    }
                    written += 1;
                }
            }
            f.written = written;
        }
    }
    if beside(&out, "stop").exists() {
        if let Some(mut c) = f.child.take() {
            drop(c.stdin.take());
            let _ = c.wait();
        }
        f.done = true;
        let _ = std::fs::write(beside(&out, "done"), f.written.to_string());
        return;
    }
    if !f.asked {
        f.asked = true;
        commands.spawn(Screenshot::primary_window()).observe(|shot: On<ScreenshotCaptured>| {
            if let Ok(p) = shot.image.clone().try_into_dynamic() {
                let p = p.into_rgb8();
                *PICTURE.lock().unwrap_or_else(|e| e.into_inner()) = Some((p.width(), p.height(), p.into_raw()));
            }
        });
    }
}

/// The pointer and the caption, over everything.
pub fn overlay(mut contexts: EguiContexts, mut caption: Local<(Option<Instant>, String)>) -> Result {
    let Some(out) = path() else { return Ok(()) };
    let ctx = contexts.ctx_mut()?;
    if caption.0.is_none_or(|t| t.elapsed().as_secs_f64() > 0.1) {
        caption.0 = Some(Instant::now());
        caption.1 = std::fs::read_to_string(beside(&out, "caption")).unwrap_or_default().trim().to_string();
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::new("capture")));
    let screen = ctx.content_rect();
    if !caption.1.is_empty() {
        let galley = ctx.fonts_mut(|f| f.layout_no_wrap(caption.1.clone(), egui::FontId::proportional(22.0), egui::Color32::WHITE));
        let size = galley.size() + egui::vec2(32.0, 16.0);
        let at = egui::pos2(screen.center().x + 130.0 - size.x / 2.0, 205.0);
        let r = egui::Rect::from_min_size(at, size);
        painter.rect_filled(r, 4.0, egui::Color32::from_rgba_unmultiplied(24, 30, 42, 225));
        painter.galley(at + egui::vec2(16.0, 8.0), galley, egui::Color32::WHITE);
    }
    if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) {
        let arrow = [(0.0, 0.0), (0.0, 18.0), (4.5, 14.0), (8.0, 21.5), (10.5, 20.5), (7.0, 13.0), (13.0, 13.0)];
        let pts: Vec<egui::Pos2> = arrow.iter().map(|(x, y)| p + egui::vec2(*x, *y)).collect();
        // Filled in convex parts: the head as a fan, then the tail.
        for part in [vec![0, 1, 2], vec![0, 2, 5], vec![0, 5, 6], vec![2, 3, 4, 5]] {
            painter.add(egui::Shape::convex_polygon(part.iter().map(|&i| pts[i]).collect(), egui::Color32::WHITE, egui::Stroke::NONE));
        }
        painter.add(egui::Shape::closed_line(pts, egui::Stroke::new(1.2, egui::Color32::BLACK)));
    }
    Ok(())
}
