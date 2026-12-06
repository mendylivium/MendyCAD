//! Saving a motion study as a video, an animated GIF, or pictures.

use std::sync::Mutex;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::window::PrimaryWindow;

use super::{After, motion, show, with};
use crate::platform;
use crate::state::Cad;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Gif,
    Png,
}

#[derive(Clone, Debug)]
pub struct Wish {
    pub format: Format,
    pub fps: f64,
    pub from: f64,
    pub to: f64,
    /// Half, or all of the size on the screen.
    pub scale: f64,
    pub path: std::path::PathBuf,
}

enum Out {
    #[cfg(not(target_arch = "wasm32"))]
    Ffmpeg { child: std::process::Child, size: (usize, usize) },
    Gif(Option<Gif>),
    Png,
}

pub struct Record {
    wish: Wish,
    out: Option<Out>,
    k: usize,
    n: usize,
    /// Frames to wait until the picture is complete.
    wait: u32,
    asked: bool,
}

impl Record {
    pub fn progress(&self) -> (usize, usize) {
        (self.k, self.n)
    }
}

/// The picture that was asked for last.
static PICTURE: Mutex<Option<(usize, usize, Vec<u8>)>> = Mutex::new(None);
static WISH: Mutex<Option<Wish>> = Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
fn tool(name: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(name);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Without a console window.
        c.creation_flags(0x0800_0000);
    }
    c
}

/// The whole window, panels and time line too (automation, for the
/// website's clips): MENDY_RECORD_WINDOW=1.
pub(super) fn whole() -> bool {
    !cfg!(target_arch = "wasm32") && std::env::var("MENDY_RECORD_WINDOW").is_ok()
}

/// Is there something that makes videos, and how?
pub fn encoder() -> Option<&'static str> {
    #[cfg(target_arch = "wasm32")]
    return None;
    #[cfg(not(target_arch = "wasm32"))]
    {
        static KNOWN: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
        *KNOWN.get_or_init(|| {
            let o = tool("ffmpeg").args(["-hide_banner", "-encoders"]).output().ok()?;
            let text = String::from_utf8_lossy(&o.stdout).into_owned();
            ["libx264", "libopenh264", "mpeg4"].into_iter().find(|e| text.split_whitespace().any(|w| w == *e))
        })
    }
}

/// Make it, after calculating it if need be.
pub(super) fn ask(cad: &mut Cad, w: Wish) {
    *WISH.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
    if cad.asm.as_ref().is_some_and(|a| a.fresh()) {
        begin(cad);
    } else {
        motion::start(cad, After::Record);
    }
}

pub(super) fn begin(cad: &mut Cad) {
    let Some(mut w) = WISH.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    *PICTURE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    cad.selection.clear();
    cad.hover = None;
    with(cad, |asm, _| {
        motion::stop(asm);
        w.to = w.to.min(asm.reach());
        w.from = w.from.clamp(0.0, w.to);
        let n = (((w.to - w.from) * w.fps).round() as usize).max(1) + 1;
        asm.motion.ui.key = None;
        asm.motion.ui.motor = None;
        asm.motion.ui.close();
        asm.motion.record = Some(Record { wish: w, out: None, k: 0, n, wait: 0, asked: false });
    });
    step(cad);
}

/// Show the next picture.
fn step(cad: &mut Cad) {
    with(cad, |asm, cad| {
        let Some(r) = &mut asm.motion.record else { return };
        let t = (r.wish.from + r.k as f64 / r.wish.fps).min(r.wish.to);
        r.wait = if r.k == 0 { 6 } else { 2 };
        r.asked = false;
        asm.pose_at(t);
        if whole() {
            // The time line follows, as it is in the picture.
            asm.motion.t = t;
        }
        show(asm, cad);
    });
}

pub(super) fn end(cad: &mut Cad, error: Option<String>) {
    let Some(r) = cad.asm.as_mut().and_then(|a| a.motion.record.take()) else { return };
    let done = r.k >= r.n;
    let result = match r.out {
        #[cfg(not(target_arch = "wasm32"))]
        Some(Out::Ffmpeg { mut child, .. }) => {
            drop(child.stdin.take());
            match child.wait_with_output() {
                Ok(o) if o.status.success() => Ok(()),
                Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
                Err(e) => Err(e.to_string()),
            }
        }
        Some(Out::Gif(Some(g))) if done => {
            let bytes = g.finish();
            if platform::WEB {
                platform::download(&r.wish.path.to_string_lossy(), &bytes);
                Ok(())
            } else {
                std::fs::write(&r.wish.path, bytes).map_err(|e| e.to_string())
            }
        }
        _ => Ok(()),
    };
    cad.set_status(match (error, result) {
        (Some(e), _) | (None, Err(e)) => format!("The animation was not saved: {e}"),
        _ if !done => "Saving the animation was cancelled.".into(),
        _ => format!("Saved {}", r.wish.path.display()),
    });
}

/// Every frame, while a video is made.
pub fn record(mut cad: ResMut<Cad>, mut commands: Commands, layout: Res<crate::ui::UiLayout>, window: Single<&Window, With<PrimaryWindow>>) {
    if cad.bypass_change_detection().asm.as_ref().is_none_or(|a| a.motion.record.is_none()) {
        return;
    }
    {
        let Some(r) = cad.asm.as_mut().and_then(|a| a.motion.record.as_mut()) else { return };
        if r.wait > 0 {
            r.wait -= 1;
            return;
        }
        if !r.asked {
            r.asked = true;
            commands.spawn(Screenshot::primary_window()).observe(|shot: On<ScreenshotCaptured>| {
                if let Ok(p) = shot.image.clone().try_into_dynamic() {
                    let p = p.into_rgb8();
                    *PICTURE.lock().unwrap_or_else(|e| e.into_inner()) = Some((p.width() as usize, p.height() as usize, p.into_raw()));
                }
            });
            return;
        }
    }
    let Some((w, h, px)) = PICTURE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    // Only the model, without the panels around it.
    let k = window.scale_factor();
    let v = layout.viewport;
    let (x0, y0) = (((v.min.x * k).ceil().max(0.0)) as usize, ((v.min.y * k).ceil().max(0.0)) as usize);
    let (x1, y1) = (((v.max.x * k) as usize).min(w), ((v.max.y * k) as usize).min(h));
    let (x0, y0, x1, y1) = if whole() { (0, 0, w / 2 * 2, h / 2 * 2) } else { (x0, y0, x1, y1) };
    if x1 < x0 + 8 || y1 < y0 + 8 {
        end(&mut cad, Some("the window is too small.".into()));
        return;
    }
    let cut: Vec<u8> = (y0..y1).flat_map(|y| px[(y * w + x0) * 3..(y * w + x1) * 3].iter().copied()).collect();
    let scale = cad.asm.as_ref().and_then(|a| a.motion.record.as_ref()).map_or(1.0, |r| r.wish.scale);
    let (w, h, px) = shrink(x1 - x0, y1 - y0, &cut, scale);
    if let Err(e) = put(&mut cad, w, h, px) {
        end(&mut cad, Some(e));
        return;
    }
    let more = cad.asm.as_mut().and_then(|a| a.motion.record.as_mut()).is_some_and(|r| {
        r.k += 1;
        r.k < r.n
    });
    if more { step(&mut cad) } else { end(&mut cad, None) }
}

/// Smaller, with an even number of pixels both ways.
fn shrink(w: usize, h: usize, px: &[u8], k: f64) -> (usize, usize, Vec<u8>) {
    let (nw, nh) = (((w as f64 * k) as usize / 2 * 2).max(2), ((h as f64 * k) as usize / 2 * 2).max(2));
    let mut out = Vec::with_capacity(nw * nh * 3);
    for y in 0..nh {
        for x in 0..nw {
            if k >= 1.0 {
                let i = (y.min(h - 1) * w + x.min(w - 1)) * 3;
                out.extend_from_slice(&px[i..i + 3]);
                continue;
            }
            let (x0, x1) = ((x as f64 / k) as usize, (((x + 1) as f64 / k).ceil() as usize).min(w));
            let (y0, y1) = ((y as f64 / k) as usize, (((y + 1) as f64 / k).ceil() as usize).min(h));
            let (mut sum, mut n) = ([0u32; 3], 0);
            for yy in y0..y1.max(y0 + 1).min(h) {
                for xx in x0..x1.max(x0 + 1).min(w) {
                    let i = (yy * w + xx) * 3;
                    for c in 0..3 {
                        sum[c] += px[i + c] as u32;
                    }
                    n += 1;
                }
            }
            out.extend(sum.map(|s| (s / n.max(1)) as u8));
        }
    }
    (nw, nh, out)
}

fn put(cad: &mut Cad, w: usize, h: usize, px: Vec<u8>) -> Result<(), String> {
    let Some(r) = cad.asm.as_mut().and_then(|a| a.motion.record.as_mut()) else { return Ok(()) };
    if r.out.is_none() {
        r.out = Some(match r.wish.format {
            Format::Gif => Out::Gif(None),
            Format::Png => Out::Png,
            #[cfg(target_arch = "wasm32")]
            Format::Mp4 => return Err("videos cannot be made here.".into()),
            #[cfg(not(target_arch = "wasm32"))]
            Format::Mp4 => {
                let codec = encoder().ok_or("ffmpeg was not found.")?;
                let mut c = tool("ffmpeg");
                c.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-r", &r.wish.fps.to_string(), "-i", "-", "-c:v", codec, "-pix_fmt", "yuv420p"]);
                c.args(if codec == "libx264" { ["-crf", "18"] } else { ["-b:v", "8M"] });
                c.args(["-movflags", "+faststart"]).arg(&r.wish.path);
                c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
                Out::Ffmpeg { child: c.spawn().map_err(|e| e.to_string())?, size: (w, h) }
            }
        });
    }
    match &mut r.out {
        #[cfg(not(target_arch = "wasm32"))]
        Some(Out::Ffmpeg { child, size }) => {
            use std::io::Write;
            if *size != (w, h) {
                return Err("the window changed its size.".into());
            }
            child.stdin.as_mut().ok_or("ffmpeg ended.")?.write_all(&px).map_err(|e| e.to_string())
        }
        Some(Out::Gif(g)) => {
            let g = g.get_or_insert_with(|| Gif::new(w, h, r.wish.fps, &px));
            if (g.w, g.h) != (w, h) {
                return Err("the window changed its size.".into());
            }
            g.add(&px);
            Ok(())
        }
        Some(Out::Png) => {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let p = &r.wish.path;
                let stem = p.file_stem().map_or(String::new(), |s| s.to_string_lossy().into_owned());
                return std::fs::write(p.with_file_name(format!("{stem}_{:04}.png", r.k)), crate::mcp::png::encode(w, h, &px)).map_err(|e| e.to_string());
            }
            #[cfg(target_arch = "wasm32")]
            return Err("only GIFs can be made here.".into());
        }
        None => Ok(()),
    }
}

/// An animated GIF: 255 colors, chosen from the first picture.
pub struct Gif {
    w: usize,
    h: usize,
    fps: f64,
    frames: usize,
    time: u32,
    palette: Vec<[u8; 3]>,
    /// The nearest color of each, with five bits per channel.
    near: Vec<u8>,
    last: Vec<u8>,
    data: Vec<u8>,
}

const CLEAR: u8 = 255;

impl Gif {
    pub fn new(w: usize, h: usize, fps: f64, px: &[u8]) -> Gif {
        // Some plain colors as well: more may appear later.
        let mut seen: Vec<[u8; 3]> = px.chunks_exact(3).step_by((w * h / 60_000).max(1)).map(|p| [p[0], p[1], p[2]]).collect();
        seen.extend((0..27 * 8).map(|i| [(i % 3 * 127) as u8, (i / 3 % 3 * 127) as u8, (i / 9 % 3 * 127) as u8]));
        // Cut the widest box in two, again and again.
        let mut boxes = vec![seen];
        let spread = |b: &Vec<[u8; 3]>| (0..3).map(|c| (b.iter().map(|p| p[c]).max().unwrap_or(0) - b.iter().map(|p| p[c]).min().unwrap_or(0), c)).max().unwrap_or((0, 0));
        while boxes.len() < 255 {
            let Some(i) = (0..boxes.len()).filter(|i| spread(&boxes[*i]).0 > 0).max_by(|a, b| {
                let k = |i: usize| spread(&boxes[i]).0 as f64 * (boxes[i].len() as f64).powf(0.4);
                k(*a).total_cmp(&k(*b))
            }) else { break };
            let mut b = boxes.swap_remove(i);
            let c = spread(&b).1;
            b.sort_unstable_by_key(|p| p[c]);
            // Not between two of the same.
            let mid = b.len() / 2;
            let at = (mid..b.len()).find(|k| *k > 0 && b[*k][c] != b[*k - 1][c]).or_else(|| (1..=mid).rev().find(|k| b[*k][c] != b[*k - 1][c])).unwrap_or(mid.max(1));
            let rest = b.split_off(at);
            boxes.push(b);
            boxes.push(rest);
        }
        let palette: Vec<[u8; 3]> = boxes.iter().map(|b| [0, 1, 2].map(|c| (b.iter().map(|p| p[c] as u64).sum::<u64>() / b.len().max(1) as u64) as u8)).collect();
        let near = (0..32768usize)
            .map(|i| {
                let c = [i >> 10, i >> 5 & 31, i & 31].map(|v| (v * 255 / 31) as i32);
                let far = |p: &[u8; 3]| (0..3).map(|k| (p[k] as i32 - c[k]).pow(2)).sum::<i32>();
                (0..palette.len()).min_by_key(|k| far(&palette[*k])).unwrap_or(0) as u8
            })
            .collect();
        let mut data = b"GIF89a".to_vec();
        data.extend((w as u16).to_le_bytes());
        data.extend((h as u16).to_le_bytes());
        data.extend([0xF7, 0, 0]);
        for k in 0..256 {
            data.extend(palette.get(k).copied().unwrap_or([0; 3]));
        }
        // Again and again, forever.
        data.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\x00\x00\x00");
        Gif { w, h, fps, frames: 0, time: 0, palette, near, last: vec![], data }
    }

    pub fn add(&mut self, px: &[u8]) {
        const BAYER: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
        let now: Vec<u8> = px
            .chunks_exact(3)
            .enumerate()
            .map(|(i, p)| {
                let d = (BAYER[(i / self.w % 4) * 4 + i % self.w % 4] - 8) / 2;
                let q = |v: u8| ((v as i32 + d).clamp(0, 255) * 31 / 255) as usize;
                self.near[q(p[0]) << 10 | q(p[1]) << 5 | q(p[2])]
            })
            .collect();
        // What stayed the same is left out.
        let diff: Vec<u8> = if self.last.is_empty() { now.clone() } else { now.iter().zip(&self.last).map(|(a, b)| if a == b { CLEAR } else { *a }).collect() };
        self.last = now;
        self.frames += 1;
        let until = (self.frames as f64 * 100.0 / self.fps).round() as u32;
        let delay = until.saturating_sub(self.time).max(2) as u16;
        self.time += delay as u32;
        self.data.extend([0x21, 0xF9, 4, 0b0000_0101]);
        self.data.extend(delay.to_le_bytes());
        self.data.extend([CLEAR, 0, 0x2C, 0, 0, 0, 0]);
        self.data.extend((self.w as u16).to_le_bytes());
        self.data.extend((self.h as u16).to_le_bytes());
        self.data.push(0);
        self.data.push(8);
        for block in lzw(&diff).chunks(255) {
            self.data.push(block.len() as u8);
            self.data.extend_from_slice(block);
        }
        self.data.push(0);
        let _ = &self.palette;
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.data.push(0x3B);
        self.data
    }
}

/// The packing of GIF, for eight bits per pixel.
fn lzw(px: &[u8]) -> Vec<u8> {
    const RESET: u32 = 256;
    const END: u32 = 257;
    let (mut out, mut bits, mut have) = (vec![], 0u32, 0u32);
    let mut emit = |code: u32, size: u32| {
        bits |= code << have;
        have += size;
        while have >= 8 {
            out.push(bits as u8);
            bits >>= 8;
            have -= 8;
        }
        (bits, have)
    };
    let mut table: std::collections::HashMap<u32, u32> = Default::default();
    let (mut next, mut size) = (258u32, 9u32);
    emit(RESET, size);
    let mut cur: Option<u32> = None;
    for p in px {
        let Some(c) = cur else {
            cur = Some(*p as u32);
            continue;
        };
        let key = c << 8 | *p as u32;
        if let Some(k) = table.get(&key) {
            cur = Some(*k);
            continue;
        }
        emit(c, size);
        if next < 4096 {
            table.insert(key, next);
            if next == 1 << size {
                size += 1;
            }
            next += 1;
        } else {
            emit(RESET, size);
            table.clear();
            (next, size) = (258, 9);
        }
        cur = Some(*p as u32);
    }
    if let Some(c) = cur {
        emit(c, size);
    }
    let (bits, have) = emit(END, size);
    if have > 0 {
        out.push(bits as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The other way round, as any viewer does it.
    fn unpack(data: &[u8]) -> Vec<u8> {
        let (mut out, mut at) = (vec![], 0usize);
        let mut table: Vec<Vec<u8>> = vec![];
        let mut size = 9;
        let mut prev: Option<Vec<u8>> = None;
        let fresh = || (0..258u32).map(|i| vec![i as u8]).collect::<Vec<_>>();
        loop {
            let code = (0..size).fold(0usize, |c, b| c | ((data[(at + b) / 8] >> ((at + b) % 8) & 1) as usize) << b);
            at += size;
            match code {
                256 => {
                    (table, size, prev) = (fresh(), 9, None);
                    continue;
                }
                257 => return out,
                _ => {}
            }
            let e = match &prev {
                Some(p) if code >= table.len() => [&p[..], &p[..1]].concat(),
                _ => table[code].clone(),
            };
            if let Some(p) = prev {
                if table.len() < 4096 {
                    table.push([&p[..], &e[..1]].concat());
                }
            }
            if table.len() == 1 << size && size < 12 {
                size += 1;
            }
            out.extend(&e);
            prev = Some(e);
        }
    }

    #[test]
    fn packs_and_unpacks() {
        let mut x = 7u32;
        for n in [1, 5, 300, 5_000, 120_000] {
            let px: Vec<u8> = (0..n).map(|i| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); if i % 7 < 4 { (i / 50) as u8 } else { (x >> 24) as u8 } }).collect();
            assert_eq!(unpack(&lzw(&px)), px, "{n}");
        }
    }

    #[test]
    fn halves() {
        let (w, h, px) = shrink(5, 4, &[10; 60], 0.5);
        assert_eq!((w, h, px), (2, 2, vec![10; 12]));
        assert_eq!(shrink(5, 4, &[10; 60], 1.0).0, 4);
    }
}
