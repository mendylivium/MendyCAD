//! Performance profiles (Options ▸ Display): how much the computer is asked
//! to draw, so that slow computers stay smooth. Automatic picks one from the
//! graphics, the processor and the memory, and goes one lower when turning
//! the view proves slow.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;

use crate::prefs::Prefs;

pub const AUTOMATIC: u8 = 0;
pub const LOW: u8 = 1;
pub const BALANCED: u8 = 2;
pub const HIGH: u8 = 3;
pub const CUSTOM: u8 = 4;

pub const PROFILES: [&str; 5] = ["Automatic", "Low-End", "Balanced", "High Quality", "Custom"];

/// What a profile sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tuning {
    pub antialias: bool,
    /// Image Quality: 0 low, 1 medium, 2 high.
    pub quality: u8,
    /// Frames a second at most; 0 = as the screen.
    pub max_fps: u8,
    /// Model edges left out while the view turns: 0 never, 1 on large
    /// models, 2 always.
    pub light_moving: u8,
    /// How many built steps are kept to rebuild from: 0 few, 1 normal, 2 many.
    pub cache: u8,
}

pub fn preset(level: u8) -> Tuning {
    match level {
        LOW => Tuning { antialias: false, quality: 0, max_fps: 30, light_moving: 2, cache: 0 },
        BALANCED => Tuning { antialias: true, quality: 1, max_fps: 60, light_moving: 1, cache: 1 },
        _ => Tuning { antialias: true, quality: 2, max_fps: 0, light_moving: 0, cache: 2 },
    }
}

/// What the preferences ask for now.
pub fn tuning(p: &Prefs) -> Tuning {
    match p.profile {
        AUTOMATIC => preset(auto_level()),
        LOW | BALANCED | HIGH => preset(p.profile),
        _ => Tuning { antialias: p.antialias, quality: p.quality.min(2), max_fps: p.max_fps, light_moving: p.light_moving.min(2), cache: p.cache.min(2) },
    }
}

/// The profile Automatic stands for (Balanced until the computer is known).
static AUTO: AtomicU8 = AtomicU8::new(BALANCED);
static WHY: Mutex<String> = Mutex::new(String::new());

pub fn auto_level() -> u8 {
    AUTO.load(Ordering::Relaxed)
}

/// Why Automatic chose what it did, for the Options window.
pub fn auto_reason() -> String {
    WHY.lock().map(|w| w.clone()).unwrap_or_default()
}

/// The kind of graphics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gpu {
    /// Drawn by the processor (no graphics driver).
    Software,
    Integrated,
    Dedicated,
    Unknown,
}

/// The profile for a computer: the graphics first; few processor threads or
/// little memory bring it down. A tablet in the browser is Low-End.
pub fn choose(gpu: Gpu, threads: usize, ram_gb: Option<f64>, tablet: bool) -> u8 {
    let mut level = match gpu {
        Gpu::Software => LOW,
        Gpu::Integrated | Gpu::Unknown => BALANCED,
        Gpu::Dedicated => HIGH,
    };
    let ram = ram_gb.unwrap_or(8.0);
    if gpu == Gpu::Integrated && (threads <= 4 || ram < 7.5) {
        level = LOW;
    }
    if ram < 5.5 || threads <= 2 || tablet {
        level = LOW;
    }
    if gpu == Gpu::Dedicated && (threads < 6 || ram < 11.5) {
        level = level.min(BALANCED);
    }
    level
}

/// Memory of the computer, in GB.
pub fn ram_gb() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kb: f64 = text.lines().find(|l| l.starts_with("MemTotal:"))?.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb / 1024.0 / 1024.0)
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Status {
            length: u32,
            load: u32,
            total: u64,
            avail: u64,
            page_total: u64,
            page_avail: u64,
            virtual_total: u64,
            virtual_avail: u64,
            extended: u64,
        }
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(s: *mut Status) -> i32;
        }
        let mut s = Status { length: std::mem::size_of::<Status>() as u32, load: 0, total: 0, avail: 0, page_total: 0, page_avail: 0, virtual_total: 0, virtual_avail: 0, extended: 0 };
        // SAFETY: MEMORYSTATUSEX, its length filled in as the call asks.
        let ok = unsafe { GlobalMemoryStatusEx(&mut s) };
        (ok != 0).then(|| s.total as f64 / 1024.0 / 1024.0 / 1024.0)
    }
    #[cfg(target_os = "macos")]
    {
        crate::mac::memory().map(|b| b as f64 / 1024.0 / 1024.0 / 1024.0)
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    None
}

/// Threads to build models on: one is left to the window, and a light
/// profile leaves half of them to everything else.
pub fn workers(t: &Tuning) -> usize {
    let n = std::thread::available_parallelism().map_or(1, |n| n.get());
    if t.cache == 0 { n / 2 } else { n - 1 }.max(1)
}

/// What the view does now, and how fast frames come while it turns.
#[derive(Resource, Default)]
pub struct Motion {
    /// The view moved in the last moment.
    pub moving: bool,
    last_move: f64,
    last_view: Option<(Vec3, Quat, Vec3)>,
    /// Frame times while turning (Automatic watches them).
    frames: Vec<f32>,
    /// Automatic wants to go one lower once the view is still.
    lower: Option<f32>,
    lowered: u8,
    known: bool,
}

/// Once the graphics are known: what Automatic stands for.
pub fn detect(adapter: Option<Res<bevy::render::renderer::RenderAdapterInfo>>, mut m: ResMut<Motion>) {
    if m.known {
        return;
    }
    let Some(a) = adapter else { return };
    m.known = true;
    // wgpu's DeviceType, which Bevy does not pass on by name.
    let gpu = match format!("{:?}", a.device_type).as_str() {
        "Cpu" => Gpu::Software,
        "IntegratedGpu" => Gpu::Integrated,
        "DiscreteGpu" => Gpu::Dedicated,
        _ => Gpu::Unknown,
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let ram = ram_gb();
    let tablet = crate::platform::WEB && crate::tablet::on();
    let level = choose(gpu, threads, ram, tablet);
    AUTO.store(level, Ordering::Relaxed);
    let kind = match gpu {
        Gpu::Software => "graphics drawn by the processor",
        Gpu::Integrated => "integrated graphics",
        Gpu::Dedicated => "dedicated graphics",
        Gpu::Unknown => "graphics",
    };
    let name = a.name.trim();
    let mut why = if name.is_empty() { kind.to_string() } else { format!("{kind} ({name})") };
    why += &format!(", {threads} processor threads");
    if let Some(r) = ram {
        why += &format!(", {r:.0} GB of memory");
    }
    if tablet {
        why += ", a tablet";
    }
    if let Ok(mut w) = WHY.lock() {
        *w = why;
    }
}

/// Whether the view moves, and with Automatic, how fast it is drawn while
/// it does. Slow turning (under 20 frames a second) takes Automatic one
/// lower, once the view is still, so that nothing is meshed again mid-turn.
pub fn watch(time: Res<Time>, cad: Res<crate::state::Cad>, cams: Query<(&Transform, &crate::camera::CadCamera)>, mut m: ResMut<Motion>) {
    let now = time.elapsed_secs_f64();
    if let Ok((tf, cam)) = cams.single() {
        let view = (tf.translation, tf.rotation, Vec3::new(cam.scale, cam.eye.unwrap_or(0.0), 0.0));
        if m.last_view.is_some_and(|v| v != view) {
            m.last_move = now;
        }
        m.last_view = Some(view);
    }
    let was = m.moving;
    m.moving = now - m.last_move < 0.25;
    let p = crate::prefs::get();
    let steady = !cad.lent && cad.loading.is_none() && !cad.needs_rebuild;
    if p.profile == AUTOMATIC && m.moving && was && steady {
        m.frames.push(time.delta_secs());
        if m.frames.len() >= 90 {
            let mut f = std::mem::take(&mut m.frames);
            f.sort_by(f32::total_cmp);
            let median = f[f.len() / 2];
            if median > 0.05 && auto_level() > LOW && m.lowered < 2 {
                m.lower = Some(median);
            }
        }
    } else if !m.moving {
        m.frames.clear();
    }
    if let (Some(median), false) = (m.lower, m.moving) {
        m.lower = None;
        m.lowered += 1;
        let level = auto_level().saturating_sub(1).max(LOW);
        AUTO.store(level, Ordering::Relaxed);
        if let Ok(mut w) = WHY.lock() {
            *w += &format!("; then lowered, as the view turned at {:.0} frames a second", 1.0 / median);
        }
    }
}

/// Model edges out of sight while the view turns, when the profile says so.
pub fn light_edges(mut commands: Commands, cad: Res<crate::state::Cad>, m: Res<Motion>, edges: Query<(Entity, Has<RenderLayers>), With<crate::scene::EdgeLines>>) {
    let t = tuning(&crate::prefs::get());
    let big = || cad.out.edges.iter().map(|e| e.points.len()).sum::<usize>() > 60_000 || cad.out.mesh.positions.len() > 300_000;
    let hide = m.moving && (t.light_moving == 2 || (t.light_moving == 1 && big()));
    for (e, hidden) in &edges {
        if hide && !hidden {
            // A layer no camera looks at.
            commands.entity(e).insert(RenderLayers::layer(31));
        } else if !hide && hidden {
            commands.entity(e).remove::<RenderLayers>();
        }
    }
}

/// No more frames a second than the profile allows (desktop; the browser
/// sets its own pace).
#[cfg(not(target_arch = "wasm32"))]
pub fn pace(mut last: Local<Option<std::time::Instant>>) {
    let fps = tuning(&crate::prefs::get()).max_fps;
    let now = std::time::Instant::now();
    if let (Some(l), true) = (*last, fps > 0) {
        let want = std::time::Duration::from_secs_f64(1.0 / fps as f64);
        let took = now - l;
        if took < want {
            std::thread::sleep(want - took);
        }
    }
    *last = Some(std::time::Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computers_get_their_profile() {
        // The low-end laptop: 2 cores, 4 threads, Intel HD 520, 8 GB.
        assert_eq!(choose(Gpu::Integrated, 4, Some(7.8), false), LOW);
        assert_eq!(choose(Gpu::Integrated, 8, Some(16.0), false), BALANCED);
        assert_eq!(choose(Gpu::Dedicated, 16, Some(32.0), false), HIGH);
        assert_eq!(choose(Gpu::Dedicated, 4, Some(16.0), false), BALANCED);
        assert_eq!(choose(Gpu::Software, 16, Some(32.0), false), LOW);
        assert_eq!(choose(Gpu::Unknown, 8, None, true), LOW);
        assert_eq!(choose(Gpu::Dedicated, 12, Some(4.0), false), LOW);
    }

    #[test]
    fn settings_from_before_profiles_are_kept() {
        // Anti-aliasing turned off by hand: Custom, as it was.
        let p = crate::prefs::read(r#"{"antialias": false, "quality": 1}"#);
        assert_eq!((p.profile, tuning(&p).antialias, tuning(&p).quality), (CUSTOM, false, 1));
        // Nothing changed: Automatic.
        assert_eq!(crate::prefs::read(r#"{"zoom_speed": 2}"#).profile, AUTOMATIC);
        // Chosen since: as chosen.
        assert_eq!(crate::prefs::read(r#"{"profile": 1, "antialias": false}"#).profile, LOW);
        // The quality of large models is apart from the profiles.
        let p = crate::prefs::read(r#"{"large_quality": 2}"#);
        assert_eq!((p.profile, p.large_quality), (AUTOMATIC, 2));
        assert_eq!(crate::prefs::read(r#"{"large_quality": 7}"#).large_quality, 0);
    }

    #[test]
    fn profiles_set_what_they_say() {
        let mut p = crate::prefs::DEFAULT;
        p.profile = LOW;
        assert_eq!(tuning(&p), preset(LOW));
        assert!(!tuning(&p).antialias && tuning(&p).quality == 0 && tuning(&p).max_fps == 30);
        p.profile = HIGH;
        assert_eq!(tuning(&p).quality, 2);
        p.profile = CUSTOM;
        (p.antialias, p.quality, p.max_fps, p.light_moving, p.cache) = (false, 2, 60, 0, 2);
        assert_eq!(tuning(&p), Tuning { antialias: false, quality: 2, max_fps: 60, light_moving: 0, cache: 2 });
    }
}
