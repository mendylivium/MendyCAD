//! Motion studies: motors and keys over time, and the movement they make.

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

use crate::assembly::{Assembly, Drive, Geom, HOLDS, MateRef, Pose, Pull, Rigid, Tie, errors, follow};

/// How a motor moves, in degrees or millimetres from where it begins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Profile {
    /// Turns per minute, or millimetres per second.
    Constant { speed: f64 },
    /// So far, within some seconds, gently at both ends.
    Distance { amount: f64, start: f64, duration: f64 },
    /// To either side by `amplitude`, so many times a second; phase in degrees.
    Oscillating { amplitude: f64, hz: f64, phase: f64 },
    /// Seconds, and where it is then.
    Table { points: Vec<(f64, f64)>, smooth: bool },
}

impl Profile {
    pub const NAMES: [&'static str; 4] = ["Constant Speed", "Distance", "Oscillating", "Data Points"];

    pub fn kind(&self) -> usize {
        match self {
            Profile::Constant { .. } => 0,
            Profile::Distance { .. } => 1,
            Profile::Oscillating { .. } => 2,
            Profile::Table { .. } => 3,
        }
    }

    pub fn fresh(kind: usize, rotary: bool) -> Profile {
        let size = if rotary { 90.0 } else { 50.0 };
        match kind {
            0 => Profile::Constant { speed: if rotary { 30.0 } else { 10.0 } },
            1 => Profile::Distance { amount: size, start: 0.0, duration: 2.0 },
            2 => Profile::Oscillating { amplitude: size / 2.0, hz: 0.5, phase: 0.0 },
            _ => Profile::Table { points: vec![(0.0, 0.0), (1.0, size), (2.0, 0.0)], smooth: true },
        }
    }

    /// Degrees or millimetres after so many seconds.
    pub fn at(&self, t: f64, rotary: bool) -> f64 {
        match self {
            Profile::Constant { speed } => speed * t * if rotary { 6.0 } else { 1.0 },
            Profile::Distance { amount, start, duration } => {
                let x = if *duration > 1e-9 { ((t - start) / duration).clamp(0.0, 1.0) } else { f64::from(t >= *start) };
                amount * x * x * (3.0 - 2.0 * x)
            }
            Profile::Oscillating { amplitude, hz, phase } => {
                let p = phase.to_radians();
                amplitude * ((std::f64::consts::TAU * hz * t + p).sin() - p.sin())
            }
            Profile::Table { points, smooth } => table(points, *smooth, t),
        }
    }
}

/// Between the points, without overshooting them if smooth.
fn table(points: &[(f64, f64)], smooth: bool, t: f64) -> f64 {
    let mut p: Vec<(f64, f64)> = points.iter().copied().filter(|p| p.0.is_finite() && p.1.is_finite()).collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    p.dedup_by(|b, a| (b.0 - a.0).abs() < 1e-9);
    let n = p.len();
    if n == 0 {
        return 0.0;
    }
    if t <= p[0].0 {
        return p[0].1;
    }
    if t >= p[n - 1].0 {
        return p[n - 1].1;
    }
    let i = p.partition_point(|x| x.0 <= t).clamp(1, n - 1) - 1;
    let slope = |k: usize| (p[k + 1].1 - p[k].1) / (p[k + 1].0 - p[k].0);
    let h = p[i + 1].0 - p[i].0;
    let x = (t - p[i].0) / h;
    if !smooth {
        return p[i].1 + (p[i + 1].1 - p[i].1) * x;
    }
    // Level where it turns around, or else the harmonic mean of both sides.
    let way = |k: usize| {
        if k == 0 || k == n - 1 {
            return 0.0;
        }
        let (a, b) = (slope(k - 1), slope(k));
        if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
    };
    let (m0, m1) = (way(i) * h, way(i + 1) * h);
    let (x2, x3) = (x * x, x * x * x);
    p[i].1 * (2.0 * x3 - 3.0 * x2 + 1.0) + m0 * (x3 - 2.0 * x2 + x) + p[i + 1].1 * (3.0 * x2 - 2.0 * x3) + m1 * (x3 - x2)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Motor {
    pub id: u32,
    pub name: String,
    pub rotary: bool,
    /// What it turns about or goes along; its component is the one that moves.
    pub on: MateRef,
    /// The component it moves relative to, if not the assembly.
    #[serde(default)]
    pub relative: Option<u32>,
    #[serde(default)]
    pub reverse: bool,
    pub profile: Profile,
    /// It runs from here to there only.
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub end: Option<f64>,
    #[serde(default)]
    pub suppressed: bool,
}

/// A coil spring between two components, or a component and the assembly.
/// It is drawn between its ends and gets shorter and longer as they move, and
/// its force is known; in a Motion Analysis it pushes them too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spring {
    pub id: u32,
    pub name: String,
    /// Its ends: a face, an edge or a vertex each; a round one holds it at
    /// its middle.
    pub a: MateRef,
    pub b: MateRef,
    /// Mean diameter of the coils, mm.
    pub diameter: f64,
    /// Diameter of the wire, mm.
    pub wire: f64,
    /// Turns between the closed end turns.
    pub coils: f64,
    /// Length without load, mm.
    pub free_length: f64,
    /// Spring rate, N/mm.
    pub stiffness: f64,
    /// N s/mm against how fast it gets longer or shorter (Motion Analysis).
    #[serde(default)]
    pub damping: f64,
    #[serde(default)]
    pub suppressed: bool,
    /// Its color, red, green, blue from 0 to 1; steel if none.
    #[serde(default)]
    pub color: Option<[f32; 3]>,
}

/// A push on a component, or a moment that turns it (Motion Analysis).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Force {
    pub id: u32,
    pub name: String,
    /// It turns the component instead of pushing it.
    pub turn: bool,
    /// Where, and along or about what: a face or an edge.
    pub on: MateRef,
    #[serde(default)]
    pub reverse: bool,
    /// The direction stays as it is when the component turns.
    #[serde(default)]
    pub still: bool,
    /// N, or N mm.
    pub much: f64,
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub end: Option<f64>,
    #[serde(default)]
    pub suppressed: bool,
}

/// What makes a study a Motion Analysis: the components have weight, and
/// forces move them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Physics {
    /// m/s2; 0: none.
    pub gravity: f64,
    /// X, Y or Z, and towards its positive end.
    pub axis: usize,
    pub up: bool,
    /// Components that no mate joins stop each other.
    pub touch: bool,
    pub friction: f64,
    /// 0: nothing comes back from a hit; 1: all of it.
    pub bounce: f64,
}

impl Default for Physics {
    fn default() -> Self {
        Physics { gravity: 9.80665, axis: 1, up: false, touch: true, friction: 0.2, bounce: 0.2 }
    }
}

impl Physics {
    /// mm/s2
    pub fn pull(&self) -> DVec3 {
        [DVec3::X, DVec3::Y, DVec3::Z][self.axis.min(2)] * self.gravity * if self.up { 1000.0 } else { -1000.0 }
    }
}

/// Where a spring is held on a face, an edge or a vertex.
pub fn end_of(g: &Geom) -> DVec3 {
    match *g {
        Geom::Point(p) | Geom::Line(p, _) | Geom::Plane(p, _) | Geom::Cylinder(p, ..) | Geom::Circle(p, ..) | Geom::Sphere(p, _) => p,
        Geom::Frame(f) => f.t,
    }
}

/// Turns at each end, closed (touching), on which it stands.
pub const END_TURNS: f64 = 1.0;

impl Spring {
    /// Fully compressed: every turn touching.
    pub fn solid_length(&self) -> f64 {
        (self.coils + 2.0 * END_TURNS + 1.0) * self.wire
    }

    /// The force it pushes its ends apart with at this length, N (negative:
    /// pulled together). Past solid it pushes as at solid.
    pub fn force(&self, length: f64) -> f64 {
        self.stiffness * (self.free_length - length.max(self.solid_length()))
    }

    /// The middle line of its wire from `p0` to `p1`, `per_turn` points a
    /// turn: a closed turn at each end, the coils evenly between. Shorter
    /// than solid it is solid, standing on `p0`.
    pub fn path(&self, p0: DVec3, p1: DVec3, per_turn: usize) -> Vec<DVec3> {
        let along = p1 - p0;
        let z = along.normalize_or(DVec3::Z);
        let x = z.any_orthonormal_vector();
        let y = z.cross(x);
        let (w, r) = (self.wire.max(1e-6), self.diameter.max(self.wire) / 2.0);
        let ends = END_TURNS * w;
        // What the coils rise in all, between the end turns.
        let rise = (along.length() - w - 2.0 * ends).max(self.coils * w);
        let turns = self.coils + 2.0 * END_TURNS;
        let n = ((turns * per_turn.max(3) as f64).ceil() as usize).max(2);
        (0..=n)
            .map(|i| {
                let k = turns * i as f64 / n as f64;
                let h = w / 2.0
                    + if k < END_TURNS {
                        k * w
                    } else if k < END_TURNS + self.coils {
                        ends + (k - END_TURNS) / self.coils.max(1e-9) * rise
                    } else {
                        ends + rise + (k - END_TURNS - self.coils) * w
                    };
                let a = k * std::f64::consts::TAU;
                p0 + z * h + (x * a.cos() + y * a.sin()) * r
            })
            .collect()
    }
}

/// How a key is reached from the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ease {
    Linear,
    Snap,
    In,
    Out,
    InOut,
}

impl Ease {
    pub const ALL: [(Ease, &'static str); 5] = [(Ease::Linear, "Linear"), (Ease::Snap, "Snap"), (Ease::In, "Ease In"), (Ease::Out, "Ease Out"), (Ease::InOut, "Ease In/Ease Out")];

    pub fn at(self, x: f64) -> f64 {
        match self {
            Ease::Linear => x,
            Ease::Snap => f64::from(x >= 1.0),
            Ease::In => x * x,
            Ease::Out => x * (2.0 - x),
            Ease::InOut => x * x * (3.0 - 2.0 * x),
        }
    }
}

/// What a key is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Target {
    View,
    Explode,
    Place(u32),
    Look(u32),
    Mate(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Pose(Pose),
    Number(f64),
    /// The middle of the view, its direction, and millimetres per pixel.
    View { target: DVec3, rot: DQuat, scale: f64 },
    /// None: the color it has by itself.
    Look { color: Option<[f32; 3]>, hidden: bool },
}

impl Value {
    fn mix(&self, o: &Value, x: f64) -> Value {
        match (self, o) {
            _ if x <= 0.0 => *self,
            _ if x >= 1.0 => *o,
            (Value::Pose(a), Value::Pose(b)) => Value::Pose(Pose { t: a.t.lerp(b.t, x), q: a.q.slerp(b.q, x).normalize() }),
            (Value::Number(a), Value::Number(b)) => Value::Number(a + (b - a) * x),
            (Value::View { target: a, rot: p, scale: s }, Value::View { target: b, rot: q, scale: r }) => Value::View { target: a.lerp(*b, x), rot: p.slerp(*q, x).normalize(), scale: s.max(1e-9) * (r.max(1e-9) / s.max(1e-9)).powf(x) },
            (Value::Look { color: Some(a), hidden }, Value::Look { color: Some(b), .. }) => Value::Look { color: Some([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * x as f32)), hidden: *hidden },
            _ => *self,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub id: u32,
    pub on: Target,
    pub t: f64,
    pub ease: Ease,
    pub value: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Once,
    Loop,
    Reciprocate,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Study {
    pub id: u32,
    pub name: String,
    pub duration: f64,
    /// Pictures per second.
    pub fps: f64,
    pub motors: Vec<Motor>,
    #[serde(default)]
    pub springs: Vec<Spring>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forces: Vec<Force>,
    /// None: an animation, in which only motors and keys move things.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physics: Option<Physics>,
    pub keys: Vec<Key>,
    pub mode: Mode,
    /// View keys move the view.
    pub views: bool,
}

impl Study {
    pub fn new(id: u32, name: String) -> Study {
        Study { id, name, duration: 5.0, fps: 30.0, motors: vec![], springs: vec![], forces: vec![], physics: None, keys: vec![], mode: Mode::Once, views: true }
    }

    pub fn frames(&self) -> usize {
        ((self.duration * self.fps).round() as usize).max(1)
    }

    /// The keys of something, in the order of time.
    pub fn keys_of(&self, on: Target) -> Vec<Key> {
        let mut v: Vec<Key> = self.keys.iter().copied().filter(|k| k.on == on).collect();
        v.sort_by(|a, b| a.t.total_cmp(&b.t));
        v
    }

    pub fn has(&self, on: Target) -> bool {
        self.keys.iter().any(|k| k.on == on)
    }

    /// What the keys ask for; None without any. Before the first one it is
    /// `base`, from which the first one is reached.
    pub fn value(&self, on: Target, base: Option<Value>, t: f64) -> Option<Value> {
        let keys = self.keys_of(on);
        let first = *keys.first()?;
        let i = keys.partition_point(|k| k.t <= t + 1e-9);
        if i == keys.len() {
            return Some(keys[i - 1].value);
        }
        let (from, at) = match (i, base) {
            (0, Some(b)) => (b, 0.0),
            (0, None) => return Some(first.value),
            _ => (keys[i - 1].value, keys[i - 1].t),
        };
        let x = if keys[i].t - at > 1e-9 { ((t - at) / (keys[i].t - at)).clamp(0.0, 1.0) } else { 0.0 };
        Some(from.mix(&keys[i].value, keys[i].ease.at(x)))
    }

    /// Put a key, in place of one that is there already.
    pub fn put(&mut self, id: u32, on: Target, t: f64, value: Value) {
        if let Some(k) = self.keys.iter_mut().find(|k| k.on == on && (k.t - t).abs() < 0.5 / self.fps.max(1.0)) {
            k.value = value;
        } else {
            self.keys.push(Key { id, on, t, ease: Ease::Linear, value });
        }
        self.duration = self.duration.max(t);
    }

    /// Without what is about things that are gone.
    pub fn clean(&mut self, a: &Assembly) {
        let comp = |id: u32| a.comps.iter().any(|c| c.id == id);
        self.motors.retain(|m| m.on.comp.is_some_and(comp));
        for m in &mut self.motors {
            m.relative = m.relative.filter(|c| comp(*c));
        }
        self.springs.retain(|s| [s.a.comp, s.b.comp].into_iter().all(|c| c.is_none_or(comp)));
        self.forces.retain(|f| f.on.comp.is_some_and(comp));
        self.keys.retain(|k| match k.on {
            Target::View | Target::Explode => true,
            Target::Place(c) | Target::Look(c) => comp(c),
            Target::Mate(m) => a.mates.iter().any(|x| x.id == m),
        });
    }
}

impl Assembly {
    pub fn clean_studies(&mut self) {
        let mut studies = std::mem::take(&mut self.studies);
        studies.iter_mut().for_each(|s| s.clean(self));
        self.studies = studies;
    }
}

/// The line a motor turns about or goes along.
pub fn axis_of(g: &Geom) -> Option<(DVec3, DVec3)> {
    match *g {
        Geom::Line(p, d) | Geom::Plane(p, d) | Geom::Cylinder(p, d, _) | Geom::Circle(p, d, _) => Some((p, d.normalize_or(DVec3::Z))),
        _ => None,
    }
}

/// A motor, as the calculation needs it.
#[derive(Clone, Debug)]
pub struct Engine {
    pub motor: u32,
    pub body: usize,
    pub relative: Option<usize>,
    pub rotary: bool,
    /// In the space of the body, with its direction.
    pub axis: (DVec3, DVec3),
    pub profile: Profile,
    pub start: f64,
    pub end: f64,
    running: Option<Drive>,
}

impl Engine {
    pub fn new(m: &Motor, body: usize, relative: Option<usize>, axis: (DVec3, DVec3)) -> Engine {
        let way = if m.reverse { -axis.1 } else { axis.1 };
        Engine { motor: m.id, body, relative, rotary: m.rotary, axis: (axis.0, way), profile: m.profile.clone(), start: m.start, end: m.end.unwrap_or(f64::INFINITY), running: None }
    }

    /// Radians or millimetres.
    pub(crate) fn at(&self, t: f64) -> f64 {
        let v = self.profile.at(t - self.start, self.rotary);
        if self.rotary { v.to_radians() } else { v }
    }
}

/// Numbers that a mate takes over time, or poses that a body takes.
#[derive(Clone, Debug)]
pub struct Track {
    /// The tie or the body.
    pub on: usize,
    pub base: Value,
    pub keys: Vec<Key>,
}

impl Track {
    pub(crate) fn at(&self, t: f64) -> Value {
        let s = Study { keys: self.keys.clone(), ..Study::new(0, String::new()) };
        self.keys.first().and_then(|k| s.value(k.on, Some(self.base), t)).unwrap_or(self.base)
    }
}

/// Why the movement cannot go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuck {
    Tie(usize),
    Motor(u32),
}

/// A movement under calculation.
pub struct Sim {
    pub t: f64,
    pub bodies: Vec<Rigid>,
    pub ties: Vec<Tie>,
    pub engines: Vec<Engine>,
    pub values: Vec<Track>,
    pub places: Vec<Track>,
    /// How fast each body went last: moved and turned, per second.
    speed: Option<Vec<(DVec3, DVec3)>>,
    /// And the motors and mates that make it move.
    rates: Vec<f64>,
}

/// Radians and shares of its length that a step may go.
const TURN: f64 = 0.06;
const SHIFT: f64 = 0.05;

fn difference(to: &Rigid, from: &Rigid) -> (DVec3, DVec3) {
    let q = to.pose.q * from.pose.q.conjugate();
    let q = if q.w < 0.0 { -q } else { q };
    (to.pose.point(to.pivot) - from.pose.point(from.pivot), q.to_scaled_axis())
}

impl Sim {
    /// Where everything is now must satisfy the mates.
    pub fn new(mut bodies: Vec<Rigid>, ties: Vec<Tie>, engines: Vec<Engine>, values: Vec<Track>, places: Vec<Track>) -> Sim {
        // What cannot move, need not be asked again at every step. A limit
        // says nothing about that.
        let rigid: Vec<Tie> = ties.iter().enumerate().filter(|(i, t)| t.limit.is_none() && !values.iter().any(|v| v.on == *i)).map(|x| x.1.clone()).collect();
        let still = crate::assembly::defined(&bodies, &rigid);
        // At a dead center something may seem unable to move that is not, so
        // all that hangs together with it must be.
        let mut group: Vec<usize> = (0..bodies.len()).collect();
        loop {
            let mut changed = false;
            for t in &ties {
                let (Some(i), Some(j)) = (t.a, t.b) else { continue };
                if !bodies[i].fixed && !bodies[j].fixed && group[i] != group[j] {
                    let g = group[i].min(group[j]);
                    (group[i], group[j], changed) = (g, g, true);
                }
            }
            if !changed {
                break;
            }
        }
        let moves: Vec<usize> = (0..bodies.len()).filter(|i| !still[*i]).map(|i| group[i]).collect();
        for (i, b) in bodies.iter_mut().enumerate() {
            b.fixed |= !moves.contains(&group[i]);
        }
        Sim { t: 0.0, bodies, ties, engines, values, places, speed: None, rates: vec![] }
    }

    /// How many steps there should be up to `t`.
    fn pieces(&self, t: f64) -> usize {
        let size = self.reach();
        let mut n: f64 = 1.0;
        // A motor may go there and back meanwhile.
        for k in 0..8 {
            let (a, b) = (self.t + (t - self.t) * k as f64 / 8.0, self.t + (t - self.t) * (k + 1) as f64 / 8.0);
            for e in &self.engines {
                let d = (e.at(b.min(e.end)) - e.at(a.min(e.end))).abs() * 8.0;
                n = n.max(if e.rotary { d / TURN } else { d / (size * SHIFT) });
            }
            for v in &self.values {
                if let (Value::Number(x), Value::Number(y)) = (v.at(a), v.at(b)) {
                    let angle = self.ties[v.on].kind == crate::assembly::MateKind::Angle;
                    let d = (y - x).abs() * 8.0;
                    n = n.max(if angle { d.to_radians() / TURN } else { d / (size * SHIFT) });
                }
            }
        }
        (n.ceil() as usize).clamp(1, 2000)
    }

    fn reach(&self) -> f64 {
        crate::assembly::reach(&self.bodies, &self.ties)
    }

    /// Go on to the time `t`.
    pub fn advance(&mut self, t: f64) -> Result<(), Stuck> {
        // Motors begin and end exactly where they should.
        let mut stops: Vec<f64> = self.engines.iter().flat_map(|e| [e.start, e.end]).filter(|x| *x > self.t + 1e-9 && *x < t - 1e-9).collect();
        stops.push(t);
        stops.sort_by(f64::total_cmp);
        for t in stops {
            let (from, n) = (self.t, self.pieces(t));
            for k in 1..=n {
                self.go(if k == n { t } else { from + (t - from) * k as f64 / n as f64 }, 0)?;
            }
        }
        Ok(())
    }

    fn go(&mut self, t: f64, depth: u32) -> Result<(), Stuck> {
        let from = self.t;
        match self.step(t, depth < 6) {
            Ok(()) => Ok(()),
            // Smaller steps may find the way.
            Err(_) if depth < 6 => {
                let mid = (from + t) / 2.0;
                self.go(mid, depth + 1)?;
                self.go(t, depth + 1)
            }
            Err(e) => Err(e),
        }
    }

    fn step(&mut self, t: f64, strict: bool) -> Result<(), Stuck> {
        let dt = (t - self.t).max(1e-12);
        let before = self.bodies.clone();
        let running = self.engines.iter().map(|e| e.running).collect::<Vec<_>>();
        for e in &mut self.engines {
            if self.t < e.start - 1e-9 || self.t >= e.end - 1e-9 {
                e.running = None;
                continue;
            }
            let rel = e.relative.map_or(Pose::default(), |r| before[r].pose);
            let at = e.at(t.min(e.end));
            match &mut e.running {
                Some(d) => d.at = at,
                None => {
                    let here = before[e.body].pose.within(&rel);
                    let was = e.at(self.t);
                    e.running = Some(Drive { body: e.body, relative: e.relative, rotary: e.rotary, axis: (here.point(e.axis.0), here.dir(e.axis.1)), from: here, at: at - was, base: was });
                }
            }
            if let Some(d) = &mut e.running {
                d.at = at - d.base;
            }
        }
        for v in &self.values {
            if let Value::Number(x) = v.at(t) {
                self.ties[v.on].value = x;
            }
        }
        for k in &mut self.ties {
            let at = |i: Option<usize>| i.map_or(Pose::default(), |i| before[i].pose);
            k.from = (at(k.a), at(k.b));
        }
        let drives: Vec<Drive> = self.engines.iter().filter_map(|e| e.running).collect();
        let size = self.reach();
        let mut pulls = vec![];
        let mut guess = before.clone();
        for p in self.places.iter().filter(|p| !before[p.on].fixed) {
            let Value::Pose(to) = p.at(t) else { continue };
            // A motor knows better.
            if drives.iter().any(|d| d.body == p.on) {
                continue;
            }
            let pivot = before[p.on].pivot;
            for v in [DVec3::ZERO, DVec3::X * size, DVec3::Y * size] {
                pulls.push(Pull { body: p.on, at: pivot + v, to: to.point(pivot + v), view: DVec3::ZERO, firm: true });
            }
            guess[p.on].pose = to;
        }
        // Driven ones go ahead of the rest.
        for (e, was) in self.engines.iter().zip(&running) {
            let Some(d) = e.running.filter(|d| !before[d.body].fixed) else { continue };
            let by = d.at - was.map_or(0.0, |w| w.at);
            let rel = d.relative.map_or(Pose::default(), |r| before[r].pose);
            let (o, a) = (rel.point(d.axis.0), rel.dir(d.axis.1));
            let b = &mut guess[d.body];
            b.pose = if d.rotary { b.pose.moved(o, DQuat::from_axis_angle(a, by), DVec3::ZERO) } else { b.pose.moved(o, DQuat::IDENTITY, a * by) };
        }
        let settle = |mut g: Vec<Rigid>| {
            let bad = follow(&mut g, &self.ties, &drives, &pulls);
            (g, bad)
        };
        let jolt = |g: &[Rigid]| {
            let (mut most, mut fast): (f64, f64) = (0.0, 0.0);
            for (i, b) in g.iter().enumerate().filter(|x| !x.1.fixed) {
                let d = difference(b, &before[i]);
                let v = self.speed.as_ref().map_or(Default::default(), |s| s[i]);
                most = most.max((d.0 - v.0 * dt).length()).max((d.1 - v.1 * dt).length() * size);
                fast = fast.max(d.0.length()).max(d.1.length() * size);
            }
            (most, fast)
        };
        let mut rates: Vec<f64> = self.engines.iter().zip(&running).map(|(e, was)| e.running.map_or(0.0, |d| (d.at - was.map_or(0.0, |w| w.at)) / dt)).collect();
        rates.extend(self.values.iter().map(|v| match (v.at(self.t), v.at(t)) {
            (Value::Number(a), Value::Number(b)) => (b - a) / dt,
            _ => 0.0,
        }));
        // Nothing that drives it begins, ends or changes its mind just now.
        let steady = pulls.is_empty() && rates.len() == self.rates.len() && rates.iter().zip(&self.rates).all(|(a, b)| (a - b).abs() <= 0.3 * b.abs());
        let (mut new, mut bad) = settle(guess);
        let (j, fast) = jolt(&new);
        // It turned sharply: maybe it took the wrong way out of a dead center.
        if let Some(s) = self.speed.as_ref().filter(|_| bad.is_some() || steady && j > 0.4 * fast && fast > 1e-7) {
            let mut on = before.clone();
            for (i, b) in on.iter_mut().enumerate().filter(|x| !x.1.fixed) {
                let p = b.pose.point(b.pivot);
                b.pose = b.pose.moved(p, DQuat::from_scaled_axis(s[i].1 * dt), s[i].0 * dt);
            }
            let (other, worse) = settle(on);
            if worse.is_none() && (bad.is_some() || jolt(&other).0 < 0.5 * j) {
                (new, bad) = (other, worse);
            }
        }
        // A leap to some other way of holding together.
        let wild = new.iter().zip(&before).any(|(n, b)| difference(n, b).1.length() > 0.8);
        if bad.is_some() || strict && wild {
            for (e, r) in self.engines.iter_mut().zip(running) {
                e.running = r;
            }
            let Some(k) = bad else { return Err(Stuck::Tie(0)) };
            return Err(match k.checked_sub(self.ties.len()) {
                Some(d) => Stuck::Motor(self.engines.iter().filter(|e| e.running.is_some()).nth(d).or(self.engines.first()).map_or(0, |e| e.motor)),
                None => Stuck::Tie(k),
            });
        }
        self.speed = Some(new.iter().zip(&before).map(|(n, b)| { let d = difference(n, b); (d.0 / dt, d.1 / dt) }).collect());
        self.rates = rates;
        self.bodies = new;
        self.t = t;
        Ok(())
    }

    /// Does everything hold as it is now?
    pub fn holds(&self) -> bool {
        errors(&self.bodies, &self.ties).iter().all(|e| *e < HOLDS)
    }
}

#[cfg(test)]
mod spring_tests {
    use super::*;
    use crate::assembly::Geo;

    fn spring() -> Spring {
        let end = MateRef { comp: None, geo: Geo::Origin };
        Spring { id: 1, name: "Spring1".into(), a: end, b: end, diameter: 20.0, wire: 2.0, coils: 8.0, free_length: 60.0, stiffness: 1.5, damping: 0.0, suppressed: false, color: None }
    }

    #[test]
    fn its_wire_runs_from_end_to_end_and_round_its_axis() {
        let s = spring();
        let (p0, p1) = (DVec3::new(5.0, 0.0, 0.0), DVec3::new(5.0, 0.0, 60.0));
        let path = s.path(p0, p1, 24);
        // It stands on one end and touches the other.
        assert!((path[0].z - 1.0).abs() < 1e-9 && (path.last().unwrap().z - 59.0).abs() < 1e-9, "{:?} {:?}", path[0], path.last());
        // Every point is on the coil's radius.
        assert!(path.iter().all(|p| ((p - DVec3::new(5.0, 0.0, p.z)).length() - 10.0).abs() < 1e-9));
        // Turns: coils and the two closed ones.
        assert_eq!(path.len(), 10 * 24 + 1);
    }

    #[test]
    fn compressed_it_is_shorter_and_pushes() {
        let s = spring();
        let (a, b) = (DVec3::ZERO, DVec3::Z);
        let free = s.path(a, b * 60.0, 24);
        let short = s.path(a, b * 40.0, 24);
        assert!((short.last().unwrap().z - 39.0).abs() < 1e-9);
        // The closed ends keep their pitch; the coils between are closer.
        assert!((free[24].z - short[24].z).abs() < 1e-9);
        assert!(short[24 * 5].z < free[24 * 5].z);
        assert!((s.force(40.0) - 30.0).abs() < 1e-9);
        assert!((s.force(70.0) + 15.0).abs() < 1e-9);
        // No shorter than solid: 11 wires.
        let solid = s.path(a, b * 5.0, 24);
        assert!((solid.last().unwrap().z - 21.0).abs() < 1e-9, "{}", solid.last().unwrap().z);
        assert!((s.force(5.0) - s.force(22.0)).abs() < 1e-9);
    }
}
