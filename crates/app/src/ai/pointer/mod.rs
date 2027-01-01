//! The AI's own pointer: what an assistant does is acted out in the window,
//! so that one can watch it work. A second pointer, which the program draws
//! (the user's mouse is never touched), goes to the button of a command, then
//! to what it is done to; the command runs, and what it made is shown as it
//! comes to be. The view can follow the work, or stay where the user has it.
//!
//! `mcp::serve` hands every request to [`Pilot::take`]; those that are acted
//! out are held here and answered when they are done. The commands are run as
//! ever, by the same code, and one of a batch after another.

pub mod draw;
mod plan;
mod show;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::mpsc::Sender;

use bevy::math::{DVec3, Quat, Vec2, Vec3};
use bevy::prelude::{App, IntoScheduleConfigs, Resource, Update};
use mendy_document::Frame;
use mendy_kernel::Kernel;
use serde_json::Value;

use crate::mcp::{self, tools};
use crate::state::Cad;
use crate::view::ViewInfo;
use plan::Place;
use show::{Show, What};

/// As fast as it gets is 0: nothing is acted out.
pub const SPEEDS: [u8; 6] = [1, 2, 3, 4, 5, 0];

pub fn speed_name(n: u8) -> String {
    if n == 0 { "Instant".into() } else { format!("{n}×") }
}

/// One request is acted out for so long at the most (seconds); the rest of
/// it runs at once. The AI waits for the answer meanwhile.
const MOST_ACTING: f32 = 45.0;
/// A request waits for the user this long (seconds), when the AI is paused
/// or the user is in the middle of something. (`mcp` gives up after 320.)
pub const PATIENCE: u64 = 200;
pub const PAUSED: &str = "The user has paused you, to work on the model themself. Nothing was done. End your turn now, and tell them to say when you should go on; look at the state of the model again before you do.";
const STOPPED: &str = "Stopped by the user. Nothing was changed by this.";
/// The pointer goes away when nothing was done for so long.
const IDLE: f64 = 5.0;
/// After so long it is another piece of work: followed again.
const REST: f64 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub chat: bool,
    pub outside: bool,
    pub speed: u8,
    pub follow: bool,
}

/// A request that is acted out.
struct Job {
    reply: Sender<Value>,
    tool: String,
    args: Value,
    /// From the chat: the round of an API call, None for its coding agent.
    chat: Option<Option<u64>>,
    /// The document it is for.
    uid: u64,
    batch: Option<tools::Batch>,
    /// Of a batch: how it all was before, to undo it.
    before: Option<mcp::Before>,
    /// How its last step left the model; another one now: the user changed it.
    left: Option<State>,
    touched: bool,
    acted: f32,
    waited: f32,
    phase: Phase,
}

type State = (mendy_document::Document, Option<mendy_document::assembly::Assembly>);

fn state_of(cad: &Cad) -> State {
    (cad.doc.clone(), cad.asm.as_ref().map(|a| a.a.clone()))
}

enum Phase {
    /// A command is to begin.
    Begin,
    /// On the way to these places; the time left at the one reached.
    Going { to: VecDeque<Place>, rest: f32 },
    /// What was made is shown. (The answer, when it was the last command.)
    Showing { left: VecDeque<Show>, answer: Option<Value> },
}

struct Glide {
    from: Vec2,
    to: Place,
    t: f32,
    total: f32,
}

#[derive(Resource)]
pub struct Pilot {
    pub cfg: Config,
    job: Option<Job>,
    /// Where the pointer is, and how it moves.
    place: Option<Place>,
    /// The same on the screen, as last seen.
    at: Option<Vec2>,
    glide: Option<Glide>,
    ripples: Vec<(Place, f32)>,
    /// Who works, and at what.
    who: String,
    words: String,
    clock: f64,
    /// When something was done last.
    busy_at: f64,
    /// What is shown now, and the old picture kept meanwhile.
    show: Option<Show>,
    old: Option<show::Old>,
    /// Between two shows a frame without one.
    gap: bool,
    pub paused: bool,
    paused_at: f64,
    /// The model as the user took it over.
    taken: Option<mendy_document::Document>,
    /// Told to the AI with the next answer.
    note: Option<String>,
    /// The user turned the view: not followed until asked to again.
    let_go: bool,
    /// The chat was working in the last frame.
    chatted: bool,
    hand: u32,
    /// Where the view was last sent.
    view: Option<Quat>,
    /// It looks straight at a sketch.
    square: bool,
    /// Calls that come until then are refused: the user pressed Stop.
    refuse_until: f64,
    /// Frames come too slowly to be watched.
    slow: u8,
}

impl Default for Pilot {
    fn default() -> Self {
        Pilot {
            cfg: Config { chat: false, outside: false, speed: 2, follow: true },
            job: None,
            place: None,
            at: None,
            glide: None,
            ripples: vec![],
            who: "AI".into(),
            words: String::new(),
            clock: 0.0,
            busy_at: -1e9,
            show: None,
            old: None,
            gap: false,
            paused: false,
            paused_at: 0.0,
            taken: None,
            note: None,
            let_go: false,
            chatted: false,
            hand: 0,
            view: None,
            square: false,
            refuse_until: -1.0,
            slow: 0,
        }
    }
}

/// "Claude" of "Claude Code (your Claude subscription)", "claude-ai" and the
/// like; "AI" of nothing.
pub fn short(name: &str) -> String {
    if name.starts_with("Other") {
        return "AI".into();
    }
    let low = name.to_lowercase();
    for (k, n) in [("claude", "Claude"), ("codex", "Codex"), ("chatgpt", "ChatGPT"), ("openai", "ChatGPT"), ("gemini", "Gemini"), ("copilot", "Copilot"), ("cursor", "Cursor")] {
        if low.contains(k) {
            return n.into();
        }
    }
    let n = name.split(" (").next().unwrap_or_default().trim();
    if n.is_empty() || n == "Other" || n.chars().count() > 20 { "AI".into() } else { n.into() }
}

/// Tools that change what is open rather than the model: nothing to act out.
fn at_once(name: &str) -> bool {
    tools::only_reads(name) || matches!(name, "new_document" | "open_document" | "save_document" | "export" | "undo" | "redo" | "set_view" | "back_to_model" | "cam" | "simulate" | "library_items" | "plugin_feature")
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Pilot>();
    app.add_systems(Update, show::draw.after(crate::scene::draw_scene).after(mcp::serve));
    app.add_systems(Update, notice_hand.after(crate::camera::navigate).before(mcp::serve));
    app.add_systems(bevy_egui::EguiPrimaryContextPass, draw::overlay.after(crate::ui::ui_system));
}

/// The user turned the view: it is theirs.
fn notice_hand(mut pilot: bevy::prelude::ResMut<Pilot>, q: bevy::prelude::Query<&crate::camera::CadCamera>) {
    let Ok(c) = q.single() else { return };
    if pilot.hand != c.hand {
        pilot.hand = c.hand;
        pilot.turned();
    }
}

impl Pilot {
    /// Each message of the user begins with following as it is set.
    fn chats(&mut self, on: bool) {
        if on && !self.chatted {
            self.let_go = false;
        }
        self.chatted = on;
    }

    /// The user turned the view while the AI works, or thinks about its next
    /// step: following waits until it is asked for, or something new begins.
    fn turned(&mut self) {
        self.view = None;
        self.let_go |= self.job.is_some() || self.at.is_some() || self.chatted;
    }

    /// As the settings say.
    pub fn configure(&mut self, focused: bool) {
        let c = {
            let mut c = super::chat();
            let s = c.settings();
            Config { chat: s.pointer, outside: s.pointer && s.pointer_outside, speed: s.pointer_speed, follow: s.follow }
        };
        // Test hook: 1 to 5, or 0, for every AI.
        static FORCED: std::sync::OnceLock<Option<u8>> = std::sync::OnceLock::new();
        self.cfg = match FORCED.get_or_init(|| std::env::var("MENDY_AI_POINTER").ok().and_then(|v| v.parse().ok())) {
            Some(n) => Config { chat: true, outside: true, speed: *n, ..c },
            None => c,
        };
        if focused {
            self.slow = 0;
        }
    }

    pub fn show(&self) -> Option<&Show> {
        self.show.as_ref()
    }

    pub fn old(&self) -> Option<&show::Old> {
        self.old.as_ref()
    }

    pub fn follows(&self) -> bool {
        self.cfg.follow && !self.let_go
    }

    /// Is the pointer or what goes with it to be seen?
    pub fn showing(&self) -> bool {
        self.paused || self.job.is_some() || self.clock - self.busy_at < IDLE || !self.ripples.is_empty()
    }

    pub fn paused_for(&self) -> f64 {
        if self.paused { self.clock - self.paused_at } else { 0.0 }
    }

    /// A request: given back if it is to be run at once.
    pub fn take(&mut self, cad: &Cad, who: String, chat: Option<Option<u64>>, tool: String, args: Value, reply: Sender<Value>) -> Option<(Sender<Value>, String, Value)> {
        if self.clock < self.refuse_until {
            let _ = reply.send(mcp::failure("The user has just stopped you. End your turn, and wait for what they say."));
            return None;
        }
        let on = if chat.is_some() { self.cfg.chat } else { self.cfg.outside };
        if !on || self.cfg.speed == 0 || cad.home {
            return Some((reply, tool, args));
        }
        let args = mcp::unquoted(&args);
        self.who = who;
        // What only looks is done at once; the pointer is there, and says so.
        let (name, inner) = match tool.as_str() {
            "execute" => (args["command"].as_str().unwrap_or_default().to_string(), args["params"].clone()),
            _ => (tool.clone(), args.clone()),
        };
        self.busy_at = self.clock;
        self.words = plan::words(&name, &inner);
        let batch = (tool == "batch").then(|| tools::Batch::new(&args));
        let quick = match &batch {
            Some(Ok(b)) => b.len() == 0,
            Some(Err(_)) => true,
            None => at_once(&name) || !tools::exists(&name) || tools::blocked(cad, &name).is_some(),
        };
        // A note for the AI goes along with something that is acted out, or
        // with what it asks: both end up in `answered`.
        if quick && self.note.is_none() {
            return Some((reply, tool, args));
        }
        crate::search::WATCHED.store(true, std::sync::atomic::Ordering::Relaxed);
        let batch = batch.and_then(Result::ok).filter(|b| b.len() > 0);
        let before = batch.is_some().then(|| mcp::Before::of(cad));
        let left = batch.is_some().then(|| state_of(cad));
        self.job = Some(Job { reply, tool, args, chat, uid: cad.uid, batch, before, left, touched: false, acted: 0.0, waited: 0.0, phase: Phase::Begin });
        None
    }

    /// One frame. True: nothing else may run now.
    pub fn tick(&mut self, dt: f32, cad: &mut Cad, kernel: &mut Kernel, vi: &ViewInfo) -> bool {
        self.clock += dt as f64;
        // A window out of sight gets a frame now and then: nobody watches.
        self.slow = if dt > 0.35 { (self.slow + 1).min(10) } else { 0 };
        // (A long build is one long frame: nothing is skipped for it.)
        let dt = dt.min(0.1);
        self.ripples.iter_mut().for_each(|r| r.1 += dt);
        self.ripples.retain(|r| r.1 < 0.55);
        self.fly(dt, cad, vi);
        if let Some(p) = self.place.as_ref().and_then(|p| p.on_screen(cad, vi)) {
            self.at = Some(p);
        }
        if self.paused {
            // The one that is held gives up in time, as those that wait do.
            if self.paused_for() > PATIENCE as f64 && self.job.is_some() {
                self.give_up(cad, kernel, PAUSED);
            }
            return true;
        }
        let Some(mut job) = self.job.take() else {
            if self.clock - self.busy_at > REST && self.at.is_some() {
                (self.at, self.place, self.glide, self.view) = (None, None, None, None);
                self.let_go = false;
                crate::search::WATCHED.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            return false;
        };
        self.busy_at = self.clock;
        let speed = self.cfg.speed.max(1) as f32 * (job.batch.as_ref().map_or(1, |b| b.len()) as f32 / 12.0).clamp(1.0, 4.0);
        let wanted = match job.chat {
            Some(round) => super::waited_for(round),
            None => true,
        };
        if !wanted {
            self.job = Some(job);
            self.give_up(cad, kernel, STOPPED);
            return true;
        }
        let end = self.advance(&mut job, dt * speed, dt, cad, kernel, vi);
        match end {
            Some(answer) => {
                self.clear(cad);
                if let Some(v) = answer {
                    let _ = job.reply.send(self.answered(v));
                }
            }
            None => self.job = Some(job),
        }
        true
    }

    /// Some: it is done, with the answer if it is not given later.
    fn advance(&mut self, job: &mut Job, dt: f32, real: f32, cad: &mut Cad, kernel: &mut Kernel, vi: &ViewInfo) -> Option<Option<Value>> {
        let quick = self.cfg.speed == 0 || job.acted > MOST_ACTING || self.slow > 2;
        job.acted += real;
        match &mut job.phase {
            Phase::Begin => {
                if cad.uid != job.uid {
                    return Some(Some(Self::broken_off(job, cad, kernel, "The user went to another document. What was done before this stays done in the one you were in.")));
                }
                let Some((name, params)) = job.current() else {
                    let b = job.batch.take()?;
                    let r = b.end(cad, kernel);
                    return Some(Some(job.settled(cad, kernel, r)));
                };
                // The user began something meanwhile: after them.
                if let Some(e) = tools::blocked(cad, &name) {
                    job.waited += real;
                    job.acted -= real;
                    self.words = "Waiting for you".into();
                    if job.waited > PATIENCE as f32 {
                        return Some(Some(Self::broken_off(job, cad, kernel, &e)));
                    }
                    return None;
                }
                let ready = tools::prepared(cad, &name, &params);
                self.words = plan::words(&name, &ready);
                let mut to = VecDeque::new();
                if !quick && !at_once(&name) {
                    if let Some(b) = plan::button(&name, &ready) {
                        self.front(cad, &b);
                        to.push_back(Place::Button(b));
                    }
                    to.extend(plan::picks(cad, &name, &ready));
                }
                job.phase = Phase::Going { to, rest: 0.0 };
                None
            }
            Phase::Going { to, rest } => {
                if quick {
                    to.clear();
                    self.glide = None;
                    *rest = 0.0;
                }
                if self.glide.is_some() {
                    return None;
                }
                if *rest > 0.0 {
                    *rest -= dt;
                    return None;
                }
                while let Some(p) = to.pop_front() {
                    // A button may not be there: its tab is not in front.
                    let Some(s) = p.on_screen(cad, vi) else { continue };
                    if let Place::Spot(w) = p {
                        self.look_near(cad, vi, w);
                    }
                    self.go(p, s, vi);
                    *rest = 0.16;
                    return None;
                }
                let (name, _) = job.current()?;
                // Something else came between: as at the beginning.
                if cad.uid != job.uid || tools::blocked(cad, &name).is_some() {
                    job.phase = Phase::Begin;
                    return None;
                }
                job.look(cad);
                let before = (!quick && !at_once(&name)).then(|| show::Before::of(cad, !matches!(name.as_str(), "fillet" | "chamfer" | "hole")));
                let asked = cad.view_requests.len();
                let (answer, failed) = job.run(cad, kernel)?;
                if job.batch.is_some() {
                    job.left = Some(state_of(cad));
                }
                let mut left: VecDeque<Show> = before.as_ref().filter(|_| !failed).map_or(vec![], |b| show::shows(cad, b)).into();
                // The view is turned for the first body: not when it is
                // followed, which does that.
                if name != "set_view" && self.follows() && left.iter().any(|s| s.about.is_some()) {
                    cad.view_requests.truncate(asked);
                }
                cad.ai.views = cad.view_requests.len();
                // The old picture stays until what grows has grown.
                if left.iter().any(|s| matches!(s.what, What::Grow(_))) {
                    self.old = before.and_then(|b| b.into_old());
                }
                self.begin_show(left.pop_front(), cad, vi);
                job.phase = Phase::Showing { left, answer };
                if matches!(job.phase, Phase::Showing { answer: Some(_), .. }) && failed {
                    return job.take_answer();
                }
                None
            }
            Phase::Showing { left, .. } => {
                if std::mem::take(&mut self.gap) {
                    let next = left.pop_front();
                    self.begin_show(next, cad, vi);
                }
                let Some(s) = &mut self.show else {
                    if !left.is_empty() {
                        self.gap = true;
                        return None;
                    }
                    self.clear(cad);
                    let done = job.take_answer();
                    job.phase = Phase::Begin;
                    return done;
                };
                s.t += dt;
                let over = s.t >= s.total || quick;
                if over {
                    s.t = s.total;
                }
                self.perform(cad);
                if over {
                    self.end_show(cad);
                }
                None
            }
        }
    }

    /// The pointer and the picture at this moment of the show.
    fn perform(&mut self, cad: &mut Cad) {
        let Some(s) = &self.show else { return };
        let e = s.eased();
        let place = match &s.what {
            What::Sketch { id, lines, dims } => {
                let (sk, frame) = (cad.doc.sketch(*id), cad.out.frames.get(id));
                sk.zip(frame).and_then(|(sk, f)| {
                    let p = match dims.iter().rev().find(|d| d.1 <= s.t) {
                        Some((d, _)) => sk.constraints.get(*d).map(|c| c.label),
                        None => show::pen(sk, lines, s.t),
                    };
                    p.map(|p| Place::Spot(f.to_world(p)))
                })
            }
            What::Grow(g) => Some(Place::Spot(g.tip(e))),
            What::Flash(_) => None,
            What::Move(from) => {
                let to = cad.asm.as_ref().and_then(|a| {
                    let (id, was) = from.first()?;
                    let now = crate::assembly::middle_of(a, *id)?;
                    let pose = a.a.comp(*id)?.pose;
                    Some(Place::Spot(was.point(pose.back(now)).lerp(now, e)))
                });
                if !crate::assembly::arrive(cad, from, e) {
                    self.end_show(cad);
                    return;
                }
                to
            }
            What::Views(list) => {
                let each = s.total / list.len() as f32;
                let n = ((s.t / each) as usize).min(list.len() - 1);
                // From one to the next, and a moment there.
                let (a, b) = (Place::View(list[n.saturating_sub(1)]), Place::View(list[n]));
                let k = ((s.t / each - n as f32) / 0.6).clamp(0.0, 1.0);
                let on = |p: &Place| cad.ai.sheet_views.iter().find(|v| *p == Place::View(v.0)).map(|v| v.1.center());
                match (on(&a), on(&b)) {
                    (Some(x), Some(y)) if k < 1.0 => Some(Place::Fixed(x.lerp(y, k * k * (3.0 - 2.0 * k)))),
                    _ => Some(b),
                }
            }
        };
        if place.is_some() {
            (self.place, self.glide) = (place, None);
        }
    }

    fn begin_show(&mut self, s: Option<Show>, cad: &mut Cad, vi: &ViewInfo) {
        self.show = s;
        let Some(s) = &mut self.show else { return };
        cad.ai.hide = self.old.is_some();
        if let What::Sketch { id, .. } = s.what {
            cad.ai.sketch = Some(id);
        }
        if let What::Move(_) = s.what {
            cad.ai.moving = false;
        }
        if let (Some((lo, hi)), true) = (s.about, self.cfg.follow && !self.let_go) {
            // The pen waits until the view is there.
            let square = s.square_to;
            if matches!(s.what, What::Sketch { .. }) {
                s.t = -0.5;
            }
            self.look_at(cad, vi, lo, hi, square);
        }
        self.perform(cad);
    }

    fn end_show(&mut self, cad: &mut Cad) {
        if let Some(s) = self.show.take() {
            match s.what {
                What::Sketch { .. } => cad.ai.sketch = None,
                What::Grow(_) => {
                    self.old = None;
                    cad.ai.hide = false;
                }
                What::Move(_) => {
                    if std::mem::take(&mut cad.ai.moving) {
                        cad.moving = None;
                    }
                }
                _ => {}
            }
        }
    }

    /// Nothing is held back any more.
    fn clear(&mut self, cad: &mut Cad) {
        self.end_show(cad);
        (self.old, self.gap) = (None, false);
        (cad.ai.hide, cad.ai.sketch) = (false, None);
    }

    /// On its way to a place.
    fn go(&mut self, to: Place, on: Vec2, vi: &ViewInfo) {
        let from = self.at.unwrap_or(Vec2::new(vi.viewport.max.x - 40.0, vi.viewport.max.y - 60.0));
        let total = (0.24 + from.distance(on) / 2600.0).min(0.62);
        self.place = Some(Place::Fixed(from));
        self.glide = Some(Glide { from, to, t: 0.0, total });
    }

    fn fly(&mut self, dt: f32, cad: &Cad, vi: &ViewInfo) {
        let speed = self.cfg.speed.max(1) as f32;
        let Some(g) = &mut self.glide else { return };
        if self.paused {
            return;
        }
        g.t += dt * speed;
        let k = (g.t / g.total).clamp(0.0, 1.0);
        let Some(end) = g.to.on_screen(cad, vi) else {
            self.glide = None;
            return;
        };
        if k >= 1.0 {
            let to = g.to.clone();
            self.ripples.push((to.clone(), 0.0));
            (self.place, self.glide) = (Some(to), None);
            return;
        }
        // A little bow, as of a hand.
        let e = k * k * (3.0 - 2.0 * k);
        let bow = (end - g.from).perp() * 0.07 * (std::f32::consts::PI * e).sin();
        self.place = Some(Place::Fixed(g.from.lerp(end, e) + bow));
    }

    /// Bring the tab of a button to the front, if the view may be changed.
    fn front(&self, cad: &mut Cad, label: &str) {
        if !self.follows() || cad.in_drawing || cad.in_assembly() {
            return;
        }
        // Some are on more than one tab.
        let tabs = crate::search::tabs_of(label);
        if cad.plugin_tab.is_none() && tabs.contains(&(cad.cm_tab as u8)) {
            return;
        }
        let tab = tabs.into_iter().min();
        if let Some(t) = tab.and_then(|t| crate::state::CmTab::ALL.into_iter().find(|x| *x as u8 == t)) {
            (cad.cm_tab, cad.plugin_tab) = (t, None);
        }
    }

    /// The view so that this box is well in it. Nothing if it is already.
    fn look_at(&mut self, cad: &mut Cad, vi: &ViewInfo, lo: DVec3, hi: DVec3, square: Option<Frame>) {
        if !self.follows() || cad.in_drawing {
            return;
        }
        let size = vi.viewport.size();
        if size.x < 50.0 || size.y < 50.0 {
            return;
        }
        let now = self.view.unwrap_or(vi.rot);
        let rot = match square {
            Some(f) => {
                crate::camera::normal_to(f.normal().as_vec3(), f.y.as_vec3())
            }
            // A solid cannot be seen from straight above its sketch.
            None if self.square || [Vec3::X, Vec3::Y, Vec3::Z].iter().any(|a| (now * Vec3::Z).dot(*a).abs() > 0.97) => crate::camera::StdView::Trimetric.rotation(),
            None => now,
        };
        // With some of what is around it, so that one knows where it is.
        let whole = cad.out.bbox.map_or(0.0, |(a, b)| a.distance(b));
        let (mid, half) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
        // (Of a component only its middle is known.)
        let big = half.max_element();
        let round = (whole * 0.06).min(if big > whole * 1e-6 { big * 1.5 } else { f64::MAX }).max(1e-3);
        let half = half.max(DVec3::splat(round) * (1.0 - half / big.max(1e-9)));
        let inv = rot.inverse();
        let corners = (0..8).map(|i| inv * (DVec3::new(if i & 1 == 0 { -half.x } else { half.x }, if i & 2 == 0 { -half.y } else { half.y }, if i & 4 == 0 { -half.z } else { half.z })).as_vec3());
        let reach = corners.fold(Vec2::ZERO, |r, c| r.max(Vec2::new(c.x.abs(), c.y.abs())));
        let close = (2.0 * reach.x / (size.x * 0.56)).max(2.0 * reach.y / (size.y * 0.52)).max(1e-4);
        // The whole model stays in sight, unless the thing would be tiny then.
        let wide = ((whole * 0.9) as f32 / size.min_element()).min(close * 3.0);
        let fit = close.max(wide);
        // Something small is seen in its place on the model, not in the middle.
        let to = match cad.out.bbox {
            Some((a, b)) if wide > close && (whole * 0.9) as f32 / size.min_element() <= close * 3.0 => mid.lerp((a + b) / 2.0, 0.8),
            _ => mid,
        };
        // Is it in sight, and neither tiny nor huge?
        let on = vi.to_screen_d(mid) - vi.viewport.center();
        let fine = now.dot(rot).abs() > 0.9999 && vi.scale > fit * 0.75 && vi.scale < fit * 2.4 && on.x.abs() + reach.x / vi.scale < size.x * 0.46 && on.y.abs() + reach.y / vi.scale < size.y * 0.42;
        (self.view, self.square) = (Some(rot), square.is_some());
        if !fine {
            cad.ai.view = Some((to.as_vec3(), rot, fit));
        }
    }

    /// A place that is picked comes into sight.
    fn look_near(&mut self, cad: &mut Cad, vi: &ViewInfo, p: DVec3) {
        if !self.follows() {
            return;
        }
        let on = vi.to_screen_d(p);
        let v = vi.viewport;
        let pad = v.size() * 0.07;
        if on.x < v.min.x + pad.x || on.x > v.max.x - pad.x || on.y < v.min.y + pad.y || on.y > v.max.y - pad.y {
            let t = vi.target.lerp(p.as_vec3(), 0.8);
            cad.ai.view = Some((t, self.view.unwrap_or(vi.rot), vi.scale));
        }
    }

    // ---- what the user can do ----

    pub fn set_follow(&mut self, on: bool) {
        self.let_go = false;
        self.cfg.follow = on;
        self.view = None;
        keep(|s| s.follow = on);
    }

    pub fn set_speed(&mut self, n: u8) {
        self.cfg.speed = n;
        keep(|s| s.pointer_speed = n);
    }

    /// The user takes over; the AI waits.
    pub fn pause(&mut self, cad: &mut Cad) {
        if self.paused {
            return;
        }
        (self.paused, self.paused_at) = (true, self.clock);
        self.taken = Some(cad.doc.clone());
        // What is done is there to be worked on.
        self.clear(cad);
        if let Some(Job { phase: Phase::Showing { left, .. }, .. }) = &mut self.job {
            left.clear();
        }
    }

    pub fn resume(&mut self, cad: &Cad) {
        self.paused = false;
        self.busy_at = self.clock;
        if let Some(old) = self.taken.take().filter(|d| *d != cad.doc) {
            self.note = Some(super::differences(&old, &cad.doc));
        }
    }

    /// Stop it all: what is held is not done.
    pub fn stop(&mut self, cad: &mut Cad, kernel: &mut Kernel) {
        let chat = self.job.as_ref().is_some_and(|j| j.chat.is_some());
        (self.paused, self.taken) = (false, None);
        self.give_up(cad, kernel, STOPPED);
        if chat || super::chat().busy() {
            super::chat().stop();
        }
        mcp::refuse_waiting(STOPPED);
        self.refuse_until = self.clock + 3.0;
        self.busy_at = self.clock - IDLE + 1.0;
    }

    fn give_up(&mut self, cad: &mut Cad, kernel: &mut Kernel, why: &str) {
        self.clear(cad);
        self.glide = None;
        if let Some(mut job) = self.job.take() {
            // A command that ran already has its answer.
            let v = match job.take_answer().flatten() {
                Some(v) => v,
                None => Self::broken_off(&mut job, cad, kernel, why),
            };
            let _ = job.reply.send(v);
        }
    }

    /// The answer to a request that does not go on. What a batch did before
    /// is undone, as it says, unless the user worked on it since.
    fn broken_off(job: &mut Job, cad: &mut Cad, kernel: &mut Kernel, why: &str) -> Value {
        job.look(cad);
        match job.batch.take() {
            Some(b) if job.touched || cad.uid != job.uid => b.halfway(why.into()),
            Some(b) => {
                let r = b.failed(why.into());
                job.settled(cad, kernel, r)
            }
            None => mcp::failure(why),
        }
    }

    /// With what the AI should know besides.
    fn answered(&mut self, mut v: Value) -> Value {
        if let (Some(n), Some(l)) = (self.note.take(), v["content"].as_array_mut()) {
            l.push(serde_json::json!({ "type": "text", "text": format!("[The user paused you and worked on the model themself: {n}. Faces, edges and sizes may not be as you knew them: look again before you go on.]") }));
        }
        v
    }
}

impl Job {
    /// Did the user change the model since the last step?
    fn look(&mut self, cad: &Cad) {
        if let Some((doc, asm)) = self.left.take() {
            self.touched |= cad.uid != self.uid || cad.doc != doc || cad.asm.as_ref().map(|a| &a.a) != asm.as_ref();
        }
    }

    /// The command that is next, and its parameters.
    fn current(&self) -> Option<(String, Value)> {
        match &self.batch {
            Some(b) => b.next().map(|(n, p)| (n.clone(), mcp::unquoted(p))),
            None if matches!(self.phase, Phase::Begin | Phase::Going { .. }) => Some(match self.tool.as_str() {
                "execute" => (self.args["command"].as_str().unwrap_or_default().to_string(), mcp::unquoted(&self.args["params"])),
                _ => (self.tool.clone(), self.args.clone()),
            }),
            None => None,
        }
    }

    /// Run it. The answer, when that was all, and whether it failed. None: a
    /// plugin answers later.
    fn run(&mut self, cad: &mut Cad, kernel: &mut Kernel) -> Option<(Option<Value>, bool)> {
        let Some(mut b) = self.batch.take() else {
            let v = mcp::run_held(cad, kernel, &self.tool, &self.args, &self.reply);
            let Some(v) = v else {
                // `serve` answers it: here it is done.
                self.phase = Phase::Showing { left: VecDeque::new(), answer: None };
                return Some((None, true));
            };
            let failed = v["isError"] == true;
            return Some((Some(v), failed));
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| b.step(cad, kernel))).unwrap_or_else(|_| Some(Some(b.failed("This is something Mendy CAD cannot do (internal error)".into()))));
        match r {
            Some(Some(end)) => {
                // The user's own work is not undone with it.
                let v = if self.touched { b.halfway(end.err().unwrap_or_default()) } else { self.settled(cad, kernel, end) };
                Some((Some(v), true))
            }
            _ => {
                self.batch = Some(b);
                Some((None, false))
            }
        }
    }

    fn settled(&mut self, cad: &mut Cad, kernel: &mut Kernel, r: Result<Value, String>) -> Value {
        let Some(before) = self.before.take() else { return r.unwrap_or_else(mcp::failure) };
        match r {
            Err(e) if self.touched => mcp::failure(e),
            r => mcp::settle(cad, kernel, &self.tool, before, r),
        }
    }

    /// Some: the request is done.
    fn take_answer(&mut self) -> Option<Option<Value>> {
        match &mut self.phase {
            Phase::Showing { answer, .. } if self.batch.is_none() => Some(answer.take()),
            _ => None,
        }
    }
}

/// Change a setting, for now and for the next time.
fn keep(change: impl FnOnce(&mut super::Settings)) {
    let mut c = super::chat();
    let mut s = c.settings().clone();
    change(&mut s);
    // (Tests must not write the settings of whoever runs them.)
    if !cfg!(test) {
        let _ = s.save();
    }
    c.settings = Some(s);
}
