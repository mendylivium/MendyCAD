//! Motion studies: calculating them, playing them, and recording videos.

use bevy::prelude::{DetectChangesMut, Quat, Query, Res, ResMut, Time, Vec3};
use mendy_document::dynamics::Needs;
use mendy_document::motion::*;

use super::*;
use crate::camera::CadCamera;

/// Where each component is in one picture.
type Places = Vec<(u32, Pose, Vec<(u64, Pose)>)>;

/// What the movement was calculated from.
#[derive(Clone, PartialEq)]
struct Basis {
    comps: Vec<(u32, u32, bool, bool, bool)>,
    poses: Vec<Pose>,
    mates: Vec<Mate>,
    patterns: Vec<Pattern>,
    parts: Vec<usize>,
    motors: Vec<Motor>,
    springs: Vec<Spring>,
    forces: Vec<Force>,
    physics: Option<Physics>,
    keys: Vec<Key>,
    duration: f64,
    fps: f64,
}

impl Basis {
    fn of(a: &Assembly, s: &Study) -> Basis {
        Basis {
            comps: a.comps.iter().map(|c| (c.id, c.part, c.fixed, c.suppressed, c.flexible)).collect(),
            poses: a.comps.iter().flat_map(|c| std::iter::once(c.pose).chain(c.flex.iter().map(|f| f.1))).collect(),
            mates: a.mates.clone(),
            patterns: a.patterns.clone(),
            parts: a.parts.iter().map(|p| p.sub.as_ref().map_or(Arc::as_ptr(&p.doc) as usize, |s| Arc::as_ptr(s) as usize)).collect(),
            motors: s.motors.clone(),
            // (Those of an animation change nothing.)
            springs: s.springs.iter().filter(|_| s.physics.is_some()).map(|x| Spring { color: None, name: String::new(), ..x.clone() }).collect(),
            forces: s.forces.iter().filter(|_| s.physics.is_some()).cloned().collect(),
            physics: s.physics,
            keys: s.keys.iter().copied().filter(|k| matches!(k.on, Target::Place(_) | Target::Mate(_))).collect(),
            duration: s.duration,
            fps: s.fps,
        }
    }

    fn same(&self, o: &Basis) -> bool {
        // Solving again moves things by next to nothing.
        let near = |a: &Pose, b: &Pose| a.t.distance(b.t) < 1e-6 && a.q.dot(b.q).abs() > 1.0 - 1e-12;
        self.poses.len() == o.poses.len() && self.poses.iter().zip(&o.poses).all(|(a, b)| near(a, b)) && Basis { poses: vec![], ..self.clone() } == Basis { poses: vec![], ..o.clone() }
    }
}

/// What to do once it is calculated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum After {
    Stay,
    Play,
    Goto(f64),
    Record,
}

struct Calc {
    study: u32,
    sim: Sim,
    ids: Vec<(u32, u64)>,
    owners: Vec<u32>,
    basis: Basis,
    /// Where everything was at last.
    comps: Vec<Component>,
    frames: Vec<Places>,
    after: After,
    /// Moved by forces.
    live: Option<Box<super::forces::Live>>,
    needs: Vec<Needs>,
}

struct Done {
    study: u32,
    basis: Basis,
    frames: Vec<Places>,
    /// It could not go on from here.
    fault: Option<(f64, String)>,
    /// What it took from picture to picture, and by which mates.
    needs: Vec<Needs>,
    owners: Vec<u32>,
    engines: Vec<u32>,
    /// Which calculation this is.
    serial: u64,
}

pub(super) struct Motion {
    /// The study that is in front, instead of the model.
    pub study: Option<u32>,
    pub t: f64,
    pub speed: f64,
    /// Forwards or backwards.
    pub playing: Option<f64>,
    calc: Option<Calc>,
    done: Option<Done>,
    /// The components as they are shown.
    pub shown: Option<Vec<Component>>,
    pub looks: HashMap<u32, [f32; 3]>,
    pub explode: f64,
    /// The model, while something is dragged.
    model: Option<(Vec<Component>, bool)>,
    /// The view goes here next.
    go: Option<(Vec3, Quat, f32)>,
    /// Where it is.
    pub view: (Vec3, Quat, f32),
    /// The kernel does not know yet what is shown.
    pub sync: bool,
    pub record: Option<super::video::Record>,
    pub ui: super::motion_ui::MotionUi,
}

impl Default for Motion {
    fn default() -> Self {
        Motion { study: None, t: 0.0, speed: 1.0, playing: None, calc: None, done: None, shown: None, looks: HashMap::new(), explode: 0.0, model: None, go: None, view: (Vec3::ZERO, Quat::IDENTITY, 0.25), sync: false, record: None, ui: Default::default() }
    }
}

impl Motion {
    pub fn calculating(&self) -> Option<f64> {
        self.calc.as_ref().map(|c| c.sim.t)
    }

    pub fn fault(&self) -> Option<&(f64, String)> {
        self.done.as_ref().filter(|d| Some(d.study) == self.study)?.fault.as_ref()
    }
}

impl Asm {
    pub fn study(&self) -> Option<&Study> {
        let id = self.motion.study?;
        self.a.studies.iter().find(|s| s.id == id)
    }

    /// Is something going on that must not be disturbed?
    pub fn in_motion(&self) -> bool {
        self.motion.playing.is_some() || self.motion.calc.is_some() || self.motion.record.is_some()
    }

    /// Is the picture meant for a video?
    pub fn recording(&self) -> bool {
        self.motion.record.is_some()
    }

    /// Is the window locked for a video? Not when the whole window is in
    /// it (automation, for the website), which then looks as it always does.
    pub fn locked(&self) -> bool {
        self.recording() && !super::video::whole()
    }

    /// Does the picture differ from what the kernel knows?
    pub fn moving(&self) -> bool {
        self.dragging() || self.in_motion() || self.motion.sync
    }

    /// Is the movement up to date?
    pub fn fresh(&self) -> bool {
        self.study().is_some_and(|s| self.motion.done.as_ref().is_some_and(|d| d.study == s.id && d.basis.same(&Basis::of(&self.a, s))))
    }

    /// As far as it goes.
    pub fn reach(&self) -> f64 {
        let Some(s) = self.study() else { return 0.0 };
        match self.motion.fault() {
            Some(f) if self.fresh() => f.0.min(s.duration),
            _ => s.duration,
        }
    }

    /// The components as they are in the picture.
    pub(super) fn visible(&self) -> &[Component] {
        self.motion.shown.as_deref().unwrap_or(&self.a.comps)
    }

    pub(crate) fn visible_pose(&self, comp: u32) -> Option<Pose> {
        self.visible().iter().find(|c| c.id == comp).map(|c| c.pose)
    }

    pub(super) fn visible_explode(&self) -> f64 {
        if self.motion.study.is_some() { self.motion.explode } else { self.explode }
    }

    pub(super) fn color_of(&self, comp: u32) -> Option<[f32; 3]> {
        let c = self.a.comp(comp)?;
        Some(self.shapes.get(&c.part)?.looks.first()?.0)
    }

    /// What something is at a time, by its keys or else by itself.
    pub(super) fn value_at(&self, on: Target, t: f64) -> Option<Value> {
        let keyed = |base: Option<Value>| self.study().and_then(|s| s.value(on, base, t)).or(base);
        match on {
            Target::View => Some(Value::View { target: self.motion.view.0.as_dvec3(), rot: self.motion.view.1.as_dquat(), scale: self.motion.view.2 as f64 }),
            Target::Explode => keyed(Some(Value::Number(0.0))),
            Target::Place(c) => Some(Value::Pose(self.visible_pose(c)?)),
            Target::Look(c) => {
                let x = self.a.comp(c)?;
                let base = Value::Look { color: self.color_of(c), hidden: x.hidden };
                keyed(Some(base))
            }
            Target::Mate(m) => {
                let m = self.a.mates.iter().find(|x| x.id == m)?;
                keyed(Some(Value::Number(m.value)))
            }
        }
    }

    // ---- calculating ----

    fn calculation(&self, after: After) -> Result<Calc, String> {
        let s = self.study().ok_or("There is no study.")?;
        let (ids, bodies) = self.bodies();
        let index: HashMap<(u32, u64), usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let mut errors = HashMap::new();
        let (mut ties, owners) = self.ties(&index, &bodies, &mut errors);
        if let Some((id, e)) = errors.iter().next() {
            let name = self.a.mates.iter().find(|m| m.id == *id).map_or("A mate", |m| m.name.as_str());
            return Err(format!("{name}: {e}"));
        }
        for t in &mut ties {
            let at = |i: Option<usize>| i.map_or(Pose::default(), |i| bodies[i].pose);
            t.from = (at(t.a), at(t.b));
        }
        let mut engines = vec![];
        for m in s.motors.iter().filter(|m| !m.suppressed) {
            let gone = || format!("{}: the face or edge it used no longer exists.", m.name);
            let axis = self.geom(&m.on).and_then(|g| axis_of(&g)).ok_or_else(gone)?;
            let id = (m.on.comp.ok_or_else(gone)?, self.kid_of(&m.on));
            // Of a suppressed component there is nothing to move.
            let Some(body) = index.get(&id).copied() else { continue };
            if bodies[body].fixed {
                return Err(format!("{} cannot move {}: it is fixed, or made by a pattern.", m.name, self.a.comp_name(id.0)));
            }
            let relative = m.relative.and_then(|c| index.get(&(c, 0)).copied());
            engines.push(Engine::new(m, body, relative, axis));
        }
        let (mut values, mut places) = (vec![], vec![]);
        for (i, id) in owners.iter().enumerate() {
            let keys = s.keys_of(Target::Mate(*id));
            if let Some(m) = self.a.mates.iter().find(|m| m.id == *id && m.kind.has_value() && m.limit.is_none() && !keys.is_empty()) {
                values.push(Track { on: i, base: Value::Number(m.value), keys });
            }
        }
        for (i, id) in ids.iter().enumerate().filter(|x| x.1.1 == 0) {
            let keys = s.keys_of(Target::Place(id.0));
            if !keys.is_empty() {
                places.push(Track { on: i, base: Value::Pose(bodies[i].pose), keys });
            }
        }
        let comps = self.a.comps.clone();
        let frames = vec![places_of(&comps)];
        let sim = Sim::new(bodies, ties, engines, values, places);
        let live = s.physics.map(|p| super::forces::Live::new(self, s, &p, &sim, &ids)).transpose()?.map(Box::new);
        let needs = live.iter().map(|_| Needs::default()).collect();
        Ok(Calc { study: s.id, sim, ids, owners, basis: Basis::of(&self.a, s), comps, frames, after, live, needs })
    }

    /// One more picture. False if it is done.
    fn calculate_one(&mut self) -> bool {
        let Some(mut c) = self.motion.calc.take() else { return false };
        let Some(s) = self.a.studies.iter().find(|s| s.id == c.study) else { return false };
        let (n, total) = (c.frames.len(), s.frames());
        let t = s.duration * n as f64 / total as f64;
        let mut fault = None;
        if n <= total {
            let went = match &mut c.live {
                Some(l) => l.advance(t).map(|()| {
                    l.place(&mut c.sim.bodies);
                    c.sim.t = t;
                    c.needs.push(l.needs());
                }),
                None => c.sim.advance(t),
            };
            match went {
                Ok(()) => {
                    // Flexible subassemblies and patterns follow.
                    let model = std::mem::replace(&mut self.a.comps, std::mem::take(&mut c.comps));
                    self.settle(&c.ids, &c.sim.bodies, &mut HashMap::new());
                    for (id, b) in c.ids.iter().zip(&mut c.sim.bodies) {
                        if let Some(x) = self.a.comp(id.0).filter(|x| id.1 == 0 && x.made_by.is_some()) {
                            b.pose = x.pose;
                        }
                    }
                    c.comps = std::mem::replace(&mut self.a.comps, model);
                    c.frames.push(places_of(&c.comps));
                }
                Err(e) => {
                    let name = match e {
                        Stuck::Motor(id) => s.motors.iter().find(|m| m.id == id).map(|m| m.name.clone()),
                        Stuck::Tie(k) => c.owners.get(k).and_then(|id| self.a.mates.iter().find(|m| m.id == *id).map(|m| m.name.clone()).or_else(|| self.a.comp(*id).map(|_| self.a.comp_name(*id)))),
                    };
                    let last = s.duration * (n - 1) as f64 / total as f64;
                    fault = Some((last, format!("The motion cannot go on after {last:.2} s: {} cannot hold together with the rest.", name.unwrap_or("a mate".into()))));
                }
            }
        }
        if fault.is_some() || c.frames.len() > total {
            static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.motion.done = Some(Done { study: c.study, basis: c.basis, frames: c.frames, fault, needs: c.needs, owners: c.owners, engines: c.sim.engines.iter().map(|e| e.motor).collect(), serial });
            return false;
        }
        self.motion.calc = Some(c);
        true
    }

    /// The components at a time, as far as it is calculated.
    pub(super) fn pose_at(&mut self, t: f64) {
        let Some(s) = self.study().cloned() else {
            self.motion.shown = None;
            return;
        };
        let t = t.clamp(0.0, s.duration);
        let frames = match (&self.motion.calc, &self.motion.done) {
            (Some(c), _) if c.study == s.id => Some(&c.frames),
            (_, Some(d)) if d.study == s.id => Some(&d.frames),
            _ => None,
        };
        let mut comps = self.a.comps.clone();
        if let Some(f) = frames {
            let i = ((t / s.duration.max(1e-9) * s.frames() as f64).round() as usize).min(f.len().max(1) - 1);
            for (id, pose, flex) in f.get(i).into_iter().flatten() {
                if let Some(c) = comps.iter_mut().find(|c| c.id == *id) {
                    (c.pose, c.flex) = (*pose, flex.clone());
                }
            }
        }
        self.motion.looks.clear();
        for c in &mut comps {
            let on = Target::Look(c.id);
            if !s.has(on) {
                continue;
            }
            if let Some(Value::Look { color, hidden }) = self.value_at(on, t) {
                c.hidden = hidden;
                if let Some(x) = color {
                    self.motion.looks.insert(c.id, x);
                }
            }
        }
        self.motion.explode = match s.value(Target::Explode, Some(Value::Number(0.0)), t) {
            Some(Value::Number(k)) => k,
            _ => 0.0,
        };
        self.motion.go = match s.value(Target::View, None, t).filter(|_| s.views) {
            Some(Value::View { target, rot, scale }) => Some((target.as_vec3(), rot.as_quat(), scale as f32)),
            _ => None,
        };
        self.motion.shown = Some(comps);
        self.motion.t = t;
        self.motion.sync = true;
    }
}

/// What a calculated movement is known by, for the plots.
pub(super) struct Known<'a> {
    pub needs: &'a [Needs],
    pub owners: &'a [u32],
    pub engines: &'a [u32],
    pub serial: u64,
    frames: &'a [Places],
}

impl Known<'_> {
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// The components as they are in a picture.
    pub fn comps(&self, asm: &Asm, i: usize) -> Vec<Component> {
        let mut comps = asm.a.comps.clone();
        for (id, pose, flex) in self.frames.get(i).into_iter().flatten() {
            if let Some(c) = comps.iter_mut().find(|c| c.id == *id) {
                (c.pose, c.flex) = (*pose, flex.clone());
            }
        }
        comps
    }

    pub fn pose(&self, comp: u32, i: usize) -> Option<Pose> {
        self.frames.get(i)?.iter().find(|p| p.0 == comp).map(|p| p.1)
    }
}

pub(super) fn known(asm: &Asm) -> Option<Known<'_>> {
    let d = asm.motion.done.as_ref().filter(|_| asm.fresh())?;
    Some(Known { needs: &d.needs, owners: &d.owners, engines: &d.engines, serial: d.serial, frames: &d.frames })
}

fn places_of(comps: &[Component]) -> Places {
    comps.iter().map(|c| (c.id, c.pose, c.flex.clone())).collect()
}

/// The components of the assembly with the poses they are shown in.
pub(super) fn refresh(asm: &mut Asm) {
    if asm.motion.study.is_some() && asm.study().is_none() {
        asm.motion.study = None;
    }
    if asm.motion.study.is_none() || asm.motion.shown.is_none() || asm.pm.is_some() {
        asm.motion.shown = None;
        return;
    }
    if asm.fresh() {
        let (t, go) = (asm.motion.t, asm.motion.go.take());
        asm.pose_at(t);
        // It is the model that changed, not the time.
        asm.motion.go = go;
        return;
    }
    let same = asm.motion.shown.as_ref().is_some_and(|s| s.len() == asm.a.comps.len() && s.iter().zip(&asm.a.comps).all(|(a, b)| a.id == b.id && a.part == b.part && a.suppressed == b.suppressed && a.flexible == b.flexible));
    if !same {
        asm.motion.shown = None;
        asm.motion.t = 0.0;
        asm.motion.looks.clear();
    }
}

/// Bring a study to the front, or the model.
pub(super) fn open(cad: &mut Cad, study: Option<u32>) {
    super::cancel(cad);
    with(cad, |asm, cad| {
        stop(asm);
        asm.motion.study = study;
        asm.motion.t = 0.0;
        asm.motion.shown = None;
        asm.motion.looks.clear();
        asm.motion.explode = 0.0;
        asm.motion.ui.key = None;
        asm.explode = 0.0;
        asm.explode_open = false;
        if study.is_some() {
            asm.pose_at(0.0);
            asm.motion.go = None;
        }
        asm.motion.sync = true;
        show(asm, cad);
    });
}

/// The model must be in front for what comes next.
pub(super) fn leave(cad: &mut Cad) {
    if cad.asm.as_ref().is_some_and(|a| a.motion.study.is_some()) {
        open(cad, None);
    }
}

/// A new study comes to the front.
pub(super) fn create(cad: &mut Cad) -> u32 {
    let mut made = 0;
    with(cad, |asm, cad| {
        asm.cancel();
        asm.checkpoint();
        made = asm.a.new_id();
        let name = asm.a.new_name("Motion Study ");
        asm.a.studies.push(Study::new(made, name));
        cad.dirty_file = true;
    });
    open(cad, Some(made));
    made
}

/// Change the study in front, as one step to undo.
pub(super) fn edit(cad: &mut Cad, f: impl FnOnce(&mut Asm, u32)) {
    with(cad, |asm, cad| {
        let Some(id) = asm.motion.study.filter(|_| asm.study().is_some()) else { return };
        stop(asm);
        asm.checkpoint();
        f(asm, id);
        cad.dirty_file = true;
    });
}

pub(super) fn study_mut(asm: &mut Asm) -> Option<&mut Study> {
    let id = asm.motion.study?;
    asm.a.studies.iter_mut().find(|s| s.id == id)
}

/// A key at the time bar.
pub(super) fn put_key(cad: &mut Cad, on: Target, t: f64, value: Value) {
    edit(cad, |asm, _| {
        let id = asm.a.new_id();
        if let Some(s) = study_mut(asm) {
            s.put(id, on, t, value);
            asm.motion.ui.key = s.keys.iter().find(|k| k.on == on && (k.t - t).abs() < 0.5 / s.fps.max(1.0)).map(|k| k.id);
        }
    });
    if !matches!(on, Target::Place(_)) {
        goto(cad, t);
    }
}

pub(super) fn stop(asm: &mut Asm) {
    asm.motion.playing = None;
    asm.motion.calc = None;
}

pub(super) fn start(cad: &mut Cad, after: After) {
    // Only what is solved can move.
    if cad.needs_rebuild {
        return;
    }
    with(cad, |asm, cad| {
        stop(asm);
        match asm.calculation(after) {
            Ok(c) => {
                asm.motion.calc = Some(c);
                cad.set_status("");
            }
            Err(e) => {
                asm.motion.done = None;
                cad.set_status(e);
            }
        }
    });
}

/// Show the time `t`, once that is calculated.
pub(super) fn goto(cad: &mut Cad, t: f64) {
    let Some(fresh) = cad.asm.as_ref().map(|a| a.fresh()) else { return };
    if !fresh {
        start(cad, After::Goto(t));
        return;
    }
    with(cad, |asm, cad| {
        asm.motion.playing = None;
        let t = t.min(asm.reach());
        asm.pose_at(t);
        show(asm, cad);
    });
}

pub(super) fn play(cad: &mut Cad, from_start: bool) {
    let Some(asm) = &cad.asm else { return };
    let at_end = asm.motion.t >= asm.reach() - 1e-6;
    if !asm.fresh() {
        start(cad, After::Play);
        return;
    }
    with(cad, |asm, _| {
        if from_start || at_end {
            asm.motion.t = 0.0;
        }
        asm.motion.playing = Some(1.0);
    });
}

/// The calculation ended.
fn finished(cad: &mut Cad, after: After) {
    let fault = cad.asm.as_ref().and_then(|a| a.motion.fault().cloned());
    if let Some((_, e)) = &fault {
        cad.set_status(e.clone());
    }
    match after {
        After::Stay => {
            let end = cad.asm.as_ref().map_or(0.0, |a| a.reach());
            goto(cad, end);
        }
        After::Play => play(cad, true),
        After::Goto(t) => goto(cad, t),
        After::Record => super::video::begin(cad),
    }
}

/// All of it at once, for programs.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn calculate_now(cad: &mut Cad) -> Result<(), String> {
    cad.set_status("");
    start(cad, After::Stay);
    if cad.asm.as_ref().is_none_or(|a| a.motion.calc.is_none()) {
        return Err(cad.status.clone());
    }
    with(cad, |asm, _| while asm.calculate_one() {});
    match cad.asm.as_ref().and_then(|a| a.motion.fault()) {
        Some(f) => Err(f.1.clone()),
        None => Ok(()),
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn show_time(cad: &mut Cad, t: f64) {
    with(cad, |asm, cad| {
        let t = t.min(asm.reach());
        asm.pose_at(t);
        show(asm, cad);
    });
}

/// Every frame: go on with whatever is going on.
pub fn tick(mut cad: ResMut<Cad>, time: Res<Time>, mut cams: Query<&mut CadCamera>, layout: Res<crate::ui::UiLayout>) {
    let Ok(mut cam) = cams.single_mut() else { return };
    {
        // Looking at it does not change it.
        let Some(asm) = cad.bypass_change_detection().asm.as_mut() else { return };
        asm.motion.view = cam.anim.map_or((cam.target, cam.rot, cam.scale), |a| a.to);
        if asm.motion.study.is_none() && asm.motion.go.is_none() {
            return;
        }
    }
    if cad.bypass_change_detection().in_drawing || cad.bypass_change_detection().home {
        leave(&mut cad);
        return;
    }
    if !cad.bypass_change_detection().in_assembly() || cad.bypass_change_detection().needs_rebuild {
        return;
    }
    let asm = cad.bypass_change_detection().asm.as_ref();
    if asm.is_none_or(|a| !a.in_motion() && a.motion.go.is_none()) {
        return;
    }
    let dt = time.delta_secs_f64().min(0.25);
    let mut after = None;
    with(&mut cad, |asm, cad| {
        if asm.motion.calc.is_some() {
            let began = bevy::platform::time::Instant::now();
            let what = asm.motion.calc.as_ref().map(|c| c.after);
            loop {
                if !asm.calculate_one() {
                    after = what;
                    break;
                }
                if began.elapsed().as_millis() >= 30 {
                    break;
                }
            }
            if let Some(t) = asm.motion.calculating() {
                let go = asm.motion.go;
                asm.pose_at(t);
                if matches!(what, Some(After::Goto(_))) {
                    asm.motion.go = go;
                }
                show(asm, cad);
            }
        } else if let Some(way) = asm.motion.playing {
            let (end, mode) = (asm.reach(), asm.study().map_or(Mode::Once, |s| s.mode));
            let mut t = asm.motion.t + dt * asm.motion.speed * way;
            let mut way = Some(way);
            if t >= end {
                (t, way) = match mode {
                    _ if end <= 1e-9 => (0.0, None),
                    Mode::Once => (end, None),
                    Mode::Loop => (t % end, way),
                    Mode::Reciprocate => ((2.0 * end - t).max(0.0), Some(-1.0)),
                };
            } else if t <= 0.0 && way == Some(-1.0) {
                (t, way) = (-t, Some(1.0));
            }
            asm.motion.playing = way;
            asm.pose_at(t);
            show(asm, cad);
        }
    });
    if let Some(a) = after {
        finished(&mut cad, a);
    }
    if let Some((t, r, s)) = cad.asm.as_mut().and_then(|a| a.motion.go.take()) {
        cam.anim = None;
        (cam.target, cam.rot, cam.scale) = (t, r, s);
    }
    let _ = layout;
}

/// The kernel gets to know what is shown, once it rests.
pub fn sync(cad: &mut Cad, kernel: &mut Kernel) {
    let asm = cad.asm.as_ref();
    if asm.is_none_or(|a| !a.motion.sync || a.in_motion() || a.dragging()) || cad.needs_rebuild {
        return;
    }
    with(cad, |asm, _cad| {
        asm.motion.sync = false;
        let items = solids(asm, asm.visible());
        kernel.set_assembly(&items);
    });
}

// ---- dragging in a study ----

/// What is shown becomes the assembly, until `drop`.
pub(super) fn take(asm: &mut Asm, dirty: bool) {
    if asm.motion.study.is_some() {
        let now = asm.visible().to_vec();
        asm.motion.model = Some((std::mem::replace(&mut asm.a.comps, now), dirty));
        asm.motion.shown = None;
    }
}

/// True if it was dragged in a study. The model is as before; with Autokey
/// the component has a key now.
pub(super) fn drop(asm: &mut Asm, cad: &mut Cad, comp: u32, kid: u64) -> bool {
    let Some((model, dirty)) = asm.motion.model.take() else { return false };
    let moved = std::mem::replace(&mut asm.a.comps, model);
    let pose = moved.iter().find(|c| c.id == comp).map(|c| c.pose);
    asm.motion.shown = Some(moved);
    asm.motion.sync = true;
    let t = asm.motion.t;
    match pose.filter(|_| asm.motion.ui.autokey && kid == 0) {
        Some(p) => {
            let id = asm.a.new_id();
            if let Some(s) = study_mut(asm) {
                s.put(id, Target::Place(comp), t, Value::Pose(p));
            }
            cad.set_status(format!("Key placed at {t:.2} s."));
        }
        None => {
            asm.undo.pop();
            cad.dirty_file = dirty;
            cad.set_status(if kid == 0 { "Right-click the component in the timeline and choose Place Key to keep this position at this time." } else { "Parts inside of a flexible subassembly can have no keys of their own. Use a motor or a mate." });
        }
    }
    true
}

// ---- in the picture ----

/// Arrows of motors: the one being made, and those that are selected.
pub fn arrows(cad: &Cad) -> Vec<Vec<Vec3>> {
    let Some(asm) = cad.asm.as_ref().filter(|a| a.editing.is_none() && a.motion.study.is_some() && a.motion.record.is_none()) else { return vec![] };
    let mut list: Vec<Motor> = vec![];
    match &asm.pm {
        Some(Pm { draft: Draft::Motor(d), .. }) if d.m.on.comp.is_some() => list.push(d.m.clone()),
        Some(Pm { draft: Draft::Force(d), .. }) if d.f.on.comp.is_some() => list.push(super::forces::as_motor(&d.f)),
        Some(_) => {}
        None => {
            list.extend(asm.study().into_iter().flat_map(|s| s.motors.iter().filter(|m| asm.motion.ui.motor == Some(m.id)).cloned()));
            list.extend(asm.study().into_iter().flat_map(|s| s.forces.iter().filter(|m| asm.motion.ui.motor == Some(m.id)).map(super::forces::as_motor)));
        }
    }
    list.iter().filter_map(|m| arrow(asm, m)).flatten().collect()
}

fn arrow(asm: &Asm, m: &Motor) -> Option<Vec<Vec<Vec3>>> {
    let comp = m.on.comp?;
    let kid = asm.kid_of(&m.on);
    let c = asm.visible().iter().find(|c| c.id == comp)?;
    let pose = match asm.flexed(comp) {
        Some((_, _, inner)) if kid != 0 => c.pose.then(&asm.kid_pose(c, inner, kid)),
        _ => c.pose,
    };
    let g = asm.geom(&m.on)?;
    let (mut o, d) = axis_of(&g)?;
    let size = asm.shape(asm.a.comp(comp)?.part).and_then(|s| s.bbox).map_or(20.0, |(a, b)| a.distance(b));
    // Along its axis, where the part is.
    if matches!(g, Geom::Cylinder(..)) {
        o += d * (asm.middle(comp) - o).dot(d);
    }
    let (o, d) = (pose.point(o), pose.dir(if m.reverse { -d } else { d }));
    let (u, v) = { let u = d.any_orthonormal_vector(); (u, d.cross(u)) };
    let head = |tip: DVec3, way: DVec3, out: DVec3, s: f64| vec![tip - way * s + out * s * 0.5, tip, tip - way * s - out * s * 0.5];
    let lines: Vec<Vec<DVec3>> = if m.rotary {
        let r = match g {
            Geom::Cylinder(.., r) | Geom::Circle(.., r) => (r * 1.6).clamp(size * 0.06, size * 0.45),
            _ => size * 0.25,
        };
        let at = |a: f64| o + (u * a.cos() + v * a.sin()) * r;
        let end = 4.7f64;
        vec![(0..=48).map(|k| at(end * k as f64 / 48.0)).collect(), head(at(end), -u * end.sin() + v * end.cos(), u * end.cos() + v * end.sin(), r * 0.45), vec![o - d * r * 0.8, o + d * r * 0.8]]
    } else {
        let l = size * 0.45;
        vec![vec![o, o + d * l], head(o + d * l, d, u, l * 0.22), head(o + d * l, d, v, l * 0.22)]
    };
    Some(lines.into_iter().map(|l| l.into_iter().map(|p| p.as_vec3()).collect()).collect())
}

// ---- wizard ----

/// Turn the view around the model.
pub(super) fn rotate_view(cad: &mut Cad, axis: usize, turns: f64, back: bool, start: f64, duration: f64) {
    let middle = cad.out.bbox.map(|(a, b)| (a + b) / 2.0);
    edit(cad, |asm, _| {
        let (target, rot, scale) = asm.motion.view;
        let target = middle.unwrap_or(target.as_dvec3());
        let dir = [DVec3::X, DVec3::Y, DVec3::Z][axis.min(2)];
        let n = (turns * 4.0).ceil().max(1.0) as usize;
        for k in 0..=n {
            let a = turns * std::f64::consts::TAU * k as f64 / n as f64 * if back { -1.0 } else { 1.0 };
            let q = (DQuat::from_axis_angle(dir, a) * rot.as_dquat()).normalize();
            let id = asm.a.new_id();
            if let Some(s) = study_mut(asm) {
                s.put(id, Target::View, start + duration * k as f64 / n as f64, Value::View { target, rot: q, scale: scale as f64 });
                s.views = true;
            }
        }
    });
}

/// Move the components apart, or together again.
pub(super) fn explode_keys(cad: &mut Cad, apart: bool, distance: f64, start: f64, duration: f64) {
    edit(cad, |asm, _| {
        let (from, to) = if apart { (0.0, distance) } else { (distance, 0.0) };
        let mut list = vec![(start, from), (start + duration, to)];
        // Until it begins, it stays as it is then.
        if !apart && start > 0.0 && asm.study().is_some_and(|s| !s.keys.iter().any(|k| k.on == Target::Explode && k.t < start - 1e-9)) {
            list.insert(0, (0.0, from));
        }
        for (t, v) in list {
            let id = asm.a.new_id();
            if let Some(s) = study_mut(asm) {
                s.put(id, Target::Explode, t, Value::Number(v));
                if let Some(k) = s.keys.iter_mut().find(|k| k.on == Target::Explode && (k.t - t).abs() < 1e-9) {
                    k.ease = Ease::InOut;
                }
            }
        }
    });
}

// ---- for programs ----

#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn add_motor(cad: &mut Cad, mut m: Motor) -> Result<String, String> {
    if cad.asm.as_ref().is_some_and(|a| a.study().is_none()) {
        let first = cad.asm.as_ref().and_then(|a| a.a.studies.first().map(|s| s.id));
        match first {
            Some(id) => open(cad, Some(id)),
            None => {
                create(cad);
            }
        }
    }
    let axis = cad.asm.as_ref().and_then(|a| axis_of(&a.geom(&m.on)?));
    if axis.is_none() {
        return Err("A motor needs a face or an edge with a direction or an axis.".into());
    }
    let mut name = String::new();
    edit(cad, |asm, _| {
        m.id = asm.a.new_id();
        m.name = asm.a.new_name(if m.rotary { "RotaryMotor" } else { "LinearMotor" });
        name = m.name.clone();
        if let Some(s) = study_mut(asm) {
            s.motors.push(m);
        }
    });
    Ok(name)
}

pub fn set_study(cad: &mut Cad, duration: f64, fps: f64) {
    edit(cad, |asm, _| {
        if let Some(s) = study_mut(asm) {
            (s.duration, s.fps) = (duration.clamp(0.1, 3600.0), fps.clamp(1.0, 120.0));
        }
    });
}

/// What a picked item is to a motor.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn motor_ref(cad: &Cad, s: &Sel) -> Option<MateRef> {
    cad.asm.as_ref()?.reference(s, None)
}

/// A key for programs: of a component's place, or of a mate's value.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn add_key(cad: &mut Cad, on: Target, t: f64, value: Value) {
    if cad.asm.as_ref().is_some_and(|a| a.study().is_none()) {
        create(cad);
    }
    edit(cad, |asm, _| {
        let id = asm.a.new_id();
        if let Some(s) = study_mut(asm) {
            s.put(id, on, t, value);
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub fn places_at(cad: &Cad, t: f64) -> Vec<(String, Pose)> {
    let Some(asm) = &cad.asm else { return vec![] };
    let (Some(s), Some(d)) = (asm.study(), &asm.motion.done) else { return vec![] };
    // Between two frames: as far from the one as from the other.
    let last = d.frames.len().max(1) - 1;
    let at = (t / s.duration.max(1e-9) * s.frames() as f64).clamp(0.0, last as f64);
    let (i, k) = (at.floor() as usize, at - at.floor());
    let (Some(a), b) = (d.frames.get(i), d.frames.get((i + 1).min(last))) else { return vec![] };
    a.iter()
        .map(|(id, p, _)| {
            let q = b.and_then(|b| b.iter().find(|x| x.0 == *id)).map_or(*p, |x| x.1);
            (asm.a.comp_name(*id), Pose { t: p.t.lerp(q.t, k), q: p.q.slerp(q.q, k) })
        })
        .collect()
}
