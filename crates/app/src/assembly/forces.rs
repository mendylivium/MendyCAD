//! Motion Analysis: studies in which the components have weight, and are
//! moved by gravity, springs and forces, and stopped by what they hit.

use bevy_egui::egui::{self, Align2, Color32, FontId, Sense, Stroke, pos2, vec2};
use glam::DMat3;
use mendy_document::dynamics::{self, Act, Needs, Touch, Weight, World};
use mendy_document::motion::*;
use mendy_fea::skin::{Shape as Hull, Skin};

use super::motion::{Known, edit, known, stop, study_mut};
use super::*;
use crate::ui::{group_opt, num_field, sel_list};

// ---- what touches ----

/// A solid as it can be hit: its surface, and points on it.
struct Solid {
    skin: Skin,
    points: Vec<DVec3>,
    middle: DVec3,
    radius: f64,
}

impl Solid {
    fn new(out: &BuildOutput) -> Option<Solid> {
        let triangles = triangles(out);
        if triangles.is_empty() {
            return None;
        }
        let skin = Skin::new(Hull { face: vec![0; triangles.len()], triangles, edges: vec![] });
        let size = (skin.hi - skin.lo).length();
        let step = size / 30.0;
        let mut points: Vec<DVec3> = vec![];
        let mut seen: HashSet<[i64; 3]> = HashSet::new();
        let mut put = |p: DVec3| if points.len() < 6000 && seen.insert((p / (size / 90.0)).round().to_array().map(|x| x as i64)) { points.push(p) };
        // Corners first: they are what hits.
        for e in out.edges.iter().filter(|e| e.solid != usize::MAX) {
            e.points.first().into_iter().chain(e.points.last()).for_each(|p| put(*p));
        }
        for e in out.edges.iter().filter(|e| e.solid != usize::MAX) {
            for w in e.points.windows(2) {
                let n = (w[0].distance(w[1]) / step).ceil().max(1.0) as usize;
                (0..n).for_each(|k| put(w[0].lerp(w[1], k as f64 / n as f64)));
            }
        }
        for t in &skin.shape.triangles {
            t.iter().for_each(|p| put(*p));
        }
        for [a, b, c] in &skin.shape.triangles {
            let n = (a.distance(*b).max(b.distance(*c)).max(c.distance(*a)) / step).ceil().clamp(1.0, 40.0) as usize;
            for i in 0..=n {
                for j in 0..=n - i {
                    put(*a + (*b - *a) * (i as f64 / n as f64) + (*c - *a) * (j as f64 / n as f64));
                }
            }
        }
        Some(Solid { middle: (skin.lo + skin.hi) / 2.0, radius: size / 2.0, skin, points })
    }
}

fn triangles(out: &BuildOutput) -> Vec<[DVec3; 3]> {
    let p = |i: u32| {
        let [x, y, z] = out.mesh.positions[i as usize];
        DVec3::new(x as f64, y as f64, z as f64)
    };
    let solid = |f: usize| out.faces.get(f).is_some_and(|f| out.bodies.get(f.solid).is_some_and(|b| !b.surface));
    out.mesh.indices.chunks_exact(3).zip(&out.mesh.tri_face).filter(|x| solid(*x.1)).map(|(t, _)| [p(t[0]), p(t[1]), p(t[2])]).collect()
}

/// The points of one body near the surface of another, looked at again only
/// when they may have come near.
struct Side {
    a: usize,
    b: usize,
    was: Option<Pose>,
    away: Vec<f64>,
    least: f64,
    run: f64,
}

struct Pairs {
    solids: Vec<Option<Arc<Solid>>>,
    sides: Vec<[Side; 2]>,
}

impl Side {
    fn new(a: usize, b: usize, n: usize) -> Side {
        Side { a, b, was: None, away: vec![0.0; n], least: 0.0, run: 0.0 }
    }

    fn find(&mut self, solids: &[Option<Arc<Solid>>], bodies: &[Rigid], margin: f64, out: &mut Vec<Touch>) {
        let (Some(a), Some(b)) = (&solids[self.a], &solids[self.b]) else { return };
        // From the space of the first to that of the second.
        let to = &bodies[self.b].pose;
        let now = bodies[self.a].pose.within(to);
        self.run += self.was.map_or(0.0, |w| w.point(a.middle).distance(now.point(a.middle)) + 2.0 * (now.q * w.q.conjugate()).xyz().length() * 1.01 * a.radius);
        self.was = Some(now);
        if self.least - self.run > margin {
            return;
        }
        let reach = (b.radius * 0.2).max(margin * 4.0);
        let mut least = f64::MAX;
        for (p, away) in a.points.iter().zip(&mut self.away) {
            *away -= self.run;
            if *away <= margin {
                let q = now.point(*p);
                *away = match b.skin.nearest(q, None, reach) {
                    None => reach,
                    Some((r, t)) => {
                        let d = r.distance(q);
                        let up = b.skin.normal(t);
                        let inside = d > 1e-7 && b.skin.holds(q);
                        let gap = if inside { -d } else { d };
                        if gap <= margin {
                            let up = if d > 1e-3 { (q - r) / gap } else { up };
                            out.push(Touch { a: self.a, b: Some(self.b), at: to.point(q), up: to.dir(up), gap });
                        }
                        gap.max(0.0)
                    }
                };
            }
            least = least.min(*away);
        }
        (self.least, self.run) = (least, 0.0);
    }
}

/// Of many places where two bodies touch, those that say as much.
fn few(mut v: Vec<Touch>, margin: f64) -> Vec<Touch> {
    v.sort_by(|a, b| a.gap.total_cmp(&b.gap));
    let mut ways: Vec<Vec<Touch>> = vec![];
    for t in v {
        match ways.iter().position(|w| w[0].up.dot(t.up) > 0.95) {
            Some(i) => ways[i].push(t),
            None if ways.len() < 6 => ways.push(vec![t]),
            None => {}
        }
    }
    let mut out = vec![];
    for w in ways {
        let near: Vec<Touch> = w.iter().copied().filter(|t| t.gap < w[0].gap + margin * 0.3).collect();
        let mut kept = vec![near[0]];
        while kept.len() < 5 {
            let far = |t: &Touch| kept.iter().map(|k| k.at.distance_squared(t.at)).fold(f64::MAX, f64::min);
            let Some(t) = near.iter().max_by(|a, b| far(a).total_cmp(&far(b))).filter(|t| far(t) > margin * margin * 0.01) else { break };
            kept.push(*t);
        }
        out.extend(kept);
    }
    out
}

impl Pairs {
    fn find(&mut self, bodies: &[Rigid]) -> Vec<Touch> {
        let one = |s: &mut [Side; 2]| {
            let mut v = vec![];
            for s in s {
                let small = self.solids[s.a].as_ref().map_or(1.0, |x| x.radius).min(self.solids[s.b].as_ref().map_or(1.0, |x| x.radius));
                let margin = (small * 0.04).clamp(0.02, 3.0);
                let from = v.len();
                s.find(&self.solids, bodies, margin, &mut v);
                // All seen from the first body of the pair.
                if s.a > s.b {
                    v[from..].iter_mut().for_each(|t| (t.a, t.b, t.up) = (t.b.unwrap(), Some(t.a), -t.up));
                }
                if s.b < s.a {
                    v = few(v, margin);
                }
            }
            v
        };
        self.sides.iter_mut().flat_map(one).collect()
    }
}

// ---- the movement ----

pub(super) struct Live {
    world: World,
    pairs: Pairs,
    /// Where each body turned about before it was given its middle of mass.
    pivots: Vec<DVec3>,
}

/// t/mm3 of a material; as water without one.
fn density(m: Option<&String>) -> f64 {
    m.and_then(|m| mendy_document::extra::MATERIALS.iter().find(|x| x.0 == m)).map_or(1000.0, |x| x.1) * 1e-12
}

impl Live {
    pub fn new(asm: &Asm, s: &Study, p: &Physics, sim: &Sim, ids: &[(u32, u64)]) -> Result<Live, String> {
        let mut bodies = sim.bodies.clone();
        let pivots = bodies.iter().map(|b| b.pivot).collect();
        let mut weights = vec![];
        let mut solids: Vec<Option<Arc<Solid>>> = vec![];
        let mut known: HashMap<usize, Option<Arc<Solid>>> = HashMap::new();
        for (b, (comp, kid)) in bodies.iter_mut().zip(ids) {
            let nothing = Weight { mass: 0.0, turn: DMat3::ZERO };
            let c = asm.a.comp(*comp);
            let shape = c.and_then(|c| asm.shapes.get(&c.part));
            let copy = c.is_some_and(|c| c.made_by.is_some());
            // (Of a flexible one, only what is inside has weight.)
            let (out, looks) = match shape {
                Some(x) if *kid != 0 => match x.kids.iter().find(|k| k.id == *kid) {
                    Some(k) => (k.out.clone(), k.leaves.first().map(|l| l.0.material.clone()).into_iter().collect()),
                    None => (Arc::new(BuildOutput::default()), vec![]),
                },
                Some(x) if asm.flexed(*comp).is_none() => (x.out.clone(), x.looks.iter().map(|l| l.1.clone()).collect::<Vec<_>>()),
                _ => (Arc::new(BuildOutput::default()), vec![]),
            };
            let (mut v, mut m, mut q) = (0.0, DVec3::ZERO, [0.0; 6]);
            // By body, each with its own material.
            for (i, _) in out.bodies.iter().enumerate().filter(|x| !x.1.surface) {
                let d = density(looks.get(i).or(looks.first()).and_then(|x| x.as_ref()));
                let own = out.mesh.indices.chunks_exact(3).zip(&out.mesh.tri_face).filter(|x| out.faces.get(*x.1).is_some_and(|f| f.solid == i)).map(|(t, _)| [t[0], t[1], t[2]].map(|i| { let [x, y, z] = out.mesh.positions[i as usize]; DVec3::new(x as f64, y as f64, z as f64) }));
                let (a, b, c) = dynamics::integrals(own);
                v += a * d;
                m += b * d;
                (0..6).for_each(|k| q[k] += c[k] * d);
            }
            if v > 0.0 {
                let (w, mid) = dynamics::weight(1.0, v, m, q);
                weights.push(w);
                b.pivot = mid;
            } else {
                weights.push(nothing);
            }
            // (Copies of a pattern go where the original takes them.)
            solids.push(if p.touch && !copy { known.entry(Arc::as_ptr(&out) as usize).or_insert_with(|| Solid::new(&out).map(Arc::new)).clone() } else { None });
        }
        if weights.iter().zip(&bodies).all(|(w, b)| b.fixed || w.mass <= 0.0) {
            return Err("Nothing can move: every component is fixed, or fully held by its mates.".into());
        }
        let joined = |i: usize, j: usize| sim.ties.iter().any(|t| (t.a == Some(i) && t.b == Some(j)) || (t.a == Some(j) && t.b == Some(i)));
        let mut sides = vec![];
        for i in 0..bodies.len() {
            for j in i + 1..bodies.len() {
                if let (Some(a), Some(b)) = (&solids[i], &solids[j])
                    && !(bodies[i].fixed && bodies[j].fixed)
                    && !joined(i, j)
                {
                    sides.push([Side::new(i, j, a.points.len()), Side::new(j, i, b.points.len())]);
                }
            }
        }
        let index = |r: &MateRef| -> Option<usize> { let id = (r.comp?, asm.kid_of(r)); ids.iter().position(|x| *x == id) };
        let mut acts = vec![];
        for f in s.forces.iter().filter(|f| !f.suppressed) {
            let gone = || format!("{}: the face or edge it used no longer exists.", f.name);
            let (o, d) = asm.geom(&f.on).and_then(|g| Some((where_on(asm, &f.on, &g)?, axis_of(&g)?.1))).ok_or_else(gone)?;
            let Some(body) = index(&f.on) else { continue };
            let d = if f.still { bodies[body].pose.dir(d) } else { d };
            acts.push(Act::Push { body, at: o, along: if f.reverse { -d } else { d }, world: f.still, turn: f.turn, much: f.much, start: f.start, end: f.end.unwrap_or(f64::INFINITY) });
        }
        for x in s.springs.iter().filter(|x| !x.suppressed) {
            let end = |r: &MateRef| asm.geom(r).map(|g| (index(r), end_of(&g))).ok_or_else(|| format!("{}: the face or edge it used no longer exists.", x.name));
            acts.push(Act::Spring { a: end(&x.a)?, b: end(&x.b)?, rate: x.stiffness, free: x.free_length, solid: x.solid_length(), damping: x.damping });
        }
        let mut world = World::new(bodies, weights, sim.ties.clone(), sim.engines.clone());
        (world.values, world.acts, world.gravity, world.friction, world.bounce) = (sim.values.clone(), acts, p.pull(), p.friction, p.bounce);
        Ok(Live { world, pairs: Pairs { solids, sides }, pivots })
    }

    pub fn advance(&mut self, t: f64) -> Result<(), Stuck> {
        let pairs = &mut self.pairs;
        self.world.advance(t, &mut |b| pairs.find(b))
    }

    pub fn place(&self, to: &mut Vec<Rigid>) {
        to.clone_from(&self.world.bodies);
        to.iter_mut().zip(&self.pivots).for_each(|(b, p)| b.pivot = *p);
    }

    pub fn needs(&self) -> Needs {
        self.world.needs.clone()
    }
}

/// The place of a face or an edge where a force acts.
fn where_on(asm: &Asm, r: &MateRef, g: &Geom) -> Option<DVec3> {
    let (o, d) = axis_of(g)?;
    Some(if matches!(g, Geom::Cylinder(..)) { o + d * (asm.middle(r.comp?) - o).dot(d) } else { o })
}

// ---- forces ----

#[derive(Clone, Debug)]
pub struct ForceDraft {
    pub editing: Option<u32>,
    pub f: Force,
    sel: Option<Sel>,
}

/// Its arrow is as that of a motor.
pub(super) fn as_motor(f: &Force) -> Motor {
    Motor { id: f.id, name: f.name.clone(), rotary: f.turn, on: f.on, relative: None, reverse: f.reverse, profile: Profile::Constant { speed: 0.0 }, start: 0.0, end: None, suppressed: f.suppressed }
}

pub fn new_force() -> Force {
    Force { id: 0, name: String::new(), turn: false, on: MateRef { comp: None, geo: Geo::Origin }, reverse: false, still: false, much: 10.0, start: 0.0, end: None, suppressed: false }
}

pub(super) fn start(cad: &mut Cad, editing: Option<u32>) {
    with(cad, |asm, cad| {
        asm.cancel();
        stop(asm);
        let old = asm.study().and_then(|s| s.forces.iter().find(|x| Some(x.id) == editing).cloned());
        let editing = old.as_ref().map(|s| s.id);
        let picked = if old.is_none() { std::mem::take(&mut cad.selection) } else { vec![] };
        asm.motion.t = 0.0;
        asm.motion.shown = None;
        asm.pm = Some(Pm { draft: Draft::Force(ForceDraft { editing, f: old.unwrap_or_else(new_force), sel: None }), saved: asm.a.clone(), made: None });
        if let Some(p) = picked.into_iter().find(|s| matches!(s, Sel::Face(_) | Sel::Edge(_))) {
            pm_pick(asm, cad, p, None);
        }
        cad.set_status("Select a face or an edge: the force acts there, along its direction or axis.");
        cad.needs_rebuild = true;
    });
}

pub(super) fn make(asm: &mut Asm, d: &mut ForceDraft) -> Option<u32> {
    d.f.on.comp?;
    let mut f = d.f.clone();
    match d.editing {
        Some(id) => {
            f.id = id;
            *study_mut(asm)?.forces.iter_mut().find(|x| x.id == id)? = f;
            Some(id)
        }
        None => {
            f.id = asm.a.new_id();
            f.name = asm.a.new_name(if f.turn { "Torque" } else { "Force" });
            let id = f.id;
            study_mut(asm)?.forces.push(f);
            Some(id)
        }
    }
}

pub(super) fn pick(asm: &Asm, cad: &mut Cad, d: &mut ForceDraft, s: Sel) {
    match asm.reference(&s, None).filter(|r| r.comp.is_some() && asm.geom(r).and_then(|g| axis_of(&g)).is_some()) {
        None => cad.set_status("Select a flat or round face, or a straight or round edge, of a component."),
        Some(r) => {
            d.f.on = r;
            d.sel = Some(s);
            cad.set_status("");
        }
    }
    cad.selection = d.sel.into_iter().collect();
}

pub(super) fn fields(ui: &mut egui::Ui, asm: &Asm, d: &mut ForceDraft, cad: &mut Cad) -> bool {
    let before = d.f.clone();
    group_opt(ui, "Type", |ui| {
        ui.radio_value(&mut d.f.turn, false, "Force");
        ui.radio_value(&mut d.f.turn, true, "Torque");
    });
    group_opt(ui, "Direction", |ui| {
        let names: Vec<String> = d.f.on.comp.iter().map(|_| asm.ref_name(&d.f.on)).collect();
        if sel_list(ui, &names, true, "Face or edge").removed.is_some() {
            d.f.on.comp = None;
            d.sel = None;
            cad.selection.clear();
        }
        ui.checkbox(&mut d.f.reverse, "Reverse direction");
        ui.checkbox(&mut d.f.still, "Keep the direction").on_hover_text("The direction stays as it is at the start. Otherwise it turns with the component.");
    });
    group_opt(ui, "Force Function", |ui| {
        if d.f.turn {
            let mut m = d.f.much / 1000.0;
            num_field(ui, "Torque", &mut m, 0.1, 0.0..=1e9, "N m");
            d.f.much = m * 1000.0;
        } else {
            num_field(ui, "Force", &mut d.f.much, 1.0, 0.0..=1e9, "N");
        }
        num_field(ui, "On at", &mut d.f.start, 0.1, 0.0..=3600.0, " s");
        let mut ends = d.f.end.is_some();
        if ui.checkbox(&mut ends, "Switch off").changed() {
            d.f.end = ends.then_some(d.f.start + 1.0);
        }
        if let Some(e) = &mut d.f.end {
            num_field(ui, "Off at", e, 0.1, 0.0..=3600.0, " s");
            *e = e.max(d.f.start + 0.001);
        }
    });
    d.f != before
}

/// Weight and contact, asked for in a window.
pub(super) fn physics_fields(ui: &mut egui::Ui, p: &mut Physics) {
    ui.label(egui::RichText::new("Gravity").strong());
    let mut on = p.gravity > 0.0;
    if ui.checkbox(&mut on, "The components have weight").changed() {
        p.gravity = if on { 9.80665 } else { 0.0 };
    }
    ui.add_enabled_ui(on, |ui| {
        ui.horizontal(|ui| {
            ui.label("Things fall to");
            let name = |axis: usize, up: bool| format!("{}{}", if up { "+" } else { "-" }, ["X", "Y", "Z"][axis.min(2)]);
            egui::ComboBox::from_id_salt("gravity_way").width(60.0).selected_text(name(p.axis, p.up)).show_ui(ui, |ui| {
                for axis in 0..3 {
                    for up in [false, true] {
                        if ui.selectable_label((p.axis, p.up) == (axis, up), name(axis, up)).clicked() {
                            (p.axis, p.up) = (axis, up);
                        }
                    }
                }
            });
        });
        num_field(ui, "Gravity", &mut p.gravity, 0.1, 0.0..=1000.0, "m/s²");
    });
    ui.separator();
    ui.label(egui::RichText::new("Contact").strong());
    ui.checkbox(&mut p.touch, "Components stop each other").on_hover_text("Those that no mate joins. Mated ones move as their mates let them.");
    ui.add_enabled_ui(p.touch, |ui| {
        num_field(ui, "Friction", &mut p.friction, 0.05, 0.0..=2.0, "");
        num_field(ui, "Bounce", &mut p.bounce, 0.05, 0.0..=1.0, "");
        ui.label(egui::RichText::new("Bounce 0: nothing comes back from a hit; 1: all of it.").weak());
    });
}

// ---- plots ----

/// What can be drawn over time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Curve {
    Motor(u32),
    Power(u32),
    Mate(u32),
    Spring(u32),
    Length(u32),
    Contact,
    Energy,
    Speed(u32),
    Turning(u32),
    /// X, Y or Z.
    Place(u32, usize),
}

#[derive(Clone, Debug, Default)]
pub(super) struct Plots {
    pub what: Option<Curve>,
    drawn: Option<(Curve, u64, Vec<f64>)>,
}

/// All that this study can say.
pub(super) fn curves(asm: &Asm) -> Vec<(Curve, String)> {
    let Some(s) = asm.study() else { return vec![] };
    let mut out = vec![];
    if s.physics.is_some() {
        for m in s.motors.iter().filter(|m| !m.suppressed) {
            out.push((Curve::Motor(m.id), format!("{}: {}", m.name, if m.rotary { "torque" } else { "force" })));
            out.push((Curve::Power(m.id), format!("{}: power", m.name)));
        }
        for m in asm.a.mates.iter().filter(|m| !m.suppressed) {
            out.push((Curve::Mate(m.id), format!("{}: reaction force", m.name)));
        }
        out.push((Curve::Contact, "Contact force".into()));
        out.push((Curve::Energy, "Kinetic energy".into()));
    }
    for m in s.springs.iter().filter(|m| !m.suppressed) {
        out.push((Curve::Spring(m.id), format!("{}: force", m.name)));
        out.push((Curve::Length(m.id), format!("{}: length", m.name)));
    }
    for c in asm.a.comps.iter().filter(|c| !c.suppressed && !c.fixed) {
        let n = asm.a.comp_name(c.id);
        out.push((Curve::Speed(c.id), format!("{n}: speed")));
        out.push((Curve::Turning(c.id), format!("{n}: turning speed")));
        for (k, x) in ["X", "Y", "Z"].into_iter().enumerate() {
            out.push((Curve::Place(c.id, k), format!("{n}: position {x}")));
        }
    }
    out
}

pub(super) fn unit(asm: &Asm, c: Curve) -> &'static str {
    match c {
        Curve::Motor(id) if asm.study().is_some_and(|s| s.motors.iter().any(|m| m.id == id && m.rotary)) => "N m",
        Curve::Motor(_) | Curve::Mate(_) | Curve::Spring(_) | Curve::Contact => "N",
        Curve::Power(_) => "W",
        Curve::Energy => "J",
        Curve::Speed(_) => "mm/s",
        Curve::Turning(_) => "rpm",
        Curve::Length(_) | Curve::Place(..) => "mm",
    }
}

/// Its values, picture by picture.
pub(super) fn values(asm: &Asm, k: &Known, c: Curve) -> Vec<f64> {
    let Some(s) = asm.study() else { return vec![] };
    let dt = s.duration / s.frames() as f64;
    let n = k.len();
    // How fast something changes, from the pictures around.
    let rate = |v: &dyn Fn(usize, usize) -> f64| -> Vec<f64> { (0..n).map(|i| { let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1)); if a == b { 0.0 } else { v(a, b) / ((b - a) as f64 * dt) } }).collect() };
    // Needs are averages from one picture to the next; the first has none.
    let from = |f: &dyn Fn(&Needs) -> f64| -> Vec<f64> { (0..n).map(|i| k.needs.get(i.max(1)).map_or(0.0, f)).collect() };
    let motor = |id: u32| k.engines.iter().position(|e| *e == id);
    match c {
        Curve::Motor(id) => {
            let by = if unit(asm, c) == "N m" { 1e-3 } else { 1.0 };
            motor(id).map_or(vec![], |i| from(&|x| x.motors.get(i).copied().unwrap_or(0.0) * by))
        }
        Curve::Power(id) => {
            let (Some(i), Some(m)) = (motor(id), s.motors.iter().find(|m| m.id == id)) else { return vec![] };
            let on = |t: f64| m.profile.at(t.clamp(m.start, m.end.unwrap_or(f64::MAX)) - m.start, m.rotary) * if m.rotary { std::f64::consts::PI / 180.0 } else { 1.0 };
            (0..n).map(|j| { let j = j.max(1); k.needs.get(j).and_then(|x| x.motors.get(i)).copied().unwrap_or(0.0) * (on(j as f64 * dt) - on((j - 1) as f64 * dt)) / dt * 1e-3 }).collect()
        }
        Curve::Mate(id) => {
            let of: Vec<usize> = k.owners.iter().enumerate().filter(|x| *x.1 == id).map(|x| x.0).collect();
            from(&|x| of.iter().map(|i| x.ties.get(*i).copied().unwrap_or(0.0)).sum())
        }
        Curve::Contact => from(&|x| x.touch),
        Curve::Energy => from(&|x| x.energy.0 * 1e-3),
        Curve::Spring(id) | Curve::Length(id) => {
            let Some(x) = s.springs.iter().find(|x| x.id == id) else { return vec![] };
            (0..n).map(|i| super::spring::ends_in(asm, x, &k.comps(asm, i)).map_or(0.0, |(a, b)| { let l = a.distance(b); if matches!(c, Curve::Length(_)) { l } else { x.force(l) } })).collect()
        }
        Curve::Speed(id) => {
            let m = asm.middle(id);
            let p: Vec<DVec3> = (0..n).map(|i| k.pose(id, i).unwrap_or_default().point(m)).collect();
            rate(&|a, b| p[b].distance(p[a]))
        }
        Curve::Turning(id) => {
            let q: Vec<glam::DQuat> = (0..n).map(|i| k.pose(id, i).unwrap_or_default().q).collect();
            rate(&|a, b| { let d = q[b] * q[a].conjugate(); 2.0 * d.xyz().length().atan2(d.w.abs()) * 30.0 / std::f64::consts::PI })
        }
        Curve::Place(id, x) => {
            let m = asm.middle(id);
            (0..n).map(|i| k.pose(id, i).unwrap_or_default().point(m)[x]).collect()
        }
    }
}

/// The window with the plots.
pub(super) fn plot_window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut plots) = cad.asm.as_mut().and_then(|a| a.motion.ui.plots.take()) else { return };
    let Some(asm) = &cad.asm else { return };
    let Some(s) = asm.study() else { return };
    let mut open = true;
    let list = curves(asm);
    if plots.what.is_none_or(|w| !list.iter().any(|x| x.0 == w)) {
        plots.what = list.first().map(|x| x.0);
    }
    let at = asm.motion.t;
    let mut to = None;
    let duration = s.duration;
    egui::Window::new("Results and Plots").open(&mut open).collapsible(false).resizable(true).default_size(vec2(430.0, 260.0)).default_pos(pos2(320.0, 180.0)).show(ctx, |ui| {
        let Some(what) = plots.what else {
            ui.label("Nothing moves in this study yet.");
            return;
        };
        let name = |w: Curve| list.iter().find(|x| x.0 == w).map_or("", |x| x.1.as_str());
        egui::ComboBox::from_id_salt("motion_plot").width(ui.available_width() - 10.0).height(360.0).selected_text(name(what)).show_ui(ui, |ui| {
            for (w, n) in &list {
                ui.selectable_value(&mut plots.what, Some(*w), n);
            }
        });
        let Some(k) = known(asm) else {
            ui.label("Press Calculate to work out the motion.");
            return;
        };
        let what = plots.what.unwrap_or(what);
        if plots.drawn.as_ref().is_none_or(|d| d.0 != what || d.1 != k.serial) {
            plots.drawn = Some((what, k.serial, values(asm, &k, what)));
        }
        let v = &plots.drawn.as_ref().unwrap().2;
        let unit = unit(asm, what);
        if v.is_empty() {
            ui.label("Nothing to draw.");
            return;
        }
        let dt = duration / s.frames() as f64;
        let (lo, hi) = v.iter().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
        let when = |x: f64| v.iter().position(|y| *y == x).unwrap_or(0) as f64 * dt;
        let num = crate::sim::num;
        ui.label(format!("Highest {} {unit} at {:.2} s, lowest {} {unit} at {:.2} s", num(hi), when(hi), num(lo), when(lo)));
        let (r, res) = ui.allocate_exact_size(ui.available_size().max(vec2(200.0, 120.0)), Sense::click_and_drag());
        let p = ui.painter_at(r);
        p.rect(r, 0.0, Color32::WHITE, Stroke::new(1.0, Color32::from_rgb(205, 208, 214)), egui::StrokeKind::Inside);
        let inner = egui::Rect::from_min_max(r.min + vec2(52.0, 8.0), r.max - vec2(8.0, 20.0));
        // Round numbers beside it, and nothing where it goes through nothing.
        let (a, b) = (lo.min(0.0), hi.max(0.0));
        let (a, b) = if b - a < 1e-12 { (a - 1.0, b + 1.0) } else { (a, b) };
        let raw = (b - a) / 5.0;
        let ten = 10f64.powf(raw.log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * ten).find(|x| *x >= raw).unwrap_or(raw);
        let (a, b) = ((a / step).floor() * step, (b / step).ceil() * step);
        let y = |x: f64| inner.bottom() - inner.height() * ((x - a) / (b - a)) as f32;
        let x = |t: f64| inner.left() + inner.width() * (t / duration.max(1e-9)) as f32;
        let small = FontId::proportional(10.5);
        let gray = Color32::from_rgb(90, 95, 105);
        for k in 0..=((b - a) / step).round() as i32 {
            let w = a + k as f64 * step;
            let w = if w.abs() < step * 1e-6 { 0.0 } else { w };
            p.line_segment([pos2(inner.left(), y(w)), pos2(inner.right(), y(w))], Stroke::new(1.0, if w == 0.0 { Color32::from_rgb(170, 175, 185) } else { Color32::from_rgb(232, 235, 240) }));
            p.text(pos2(inner.left() - 4.0, y(w)), Align2::RIGHT_CENTER, num(w), small.clone(), gray);
        }
        for k in 0..=4 {
            let t = duration * k as f64 / 4.0;
            p.text(pos2(x(t), inner.bottom() + 3.0), if k == 4 { Align2::RIGHT_TOP } else { Align2::CENTER_TOP }, format!("{t:.2} s"), small.clone(), gray);
        }
        p.add(egui::Shape::line(v.iter().enumerate().map(|(i, w)| pos2(x(i as f64 * dt), y(*w))).collect(), Stroke::new(1.6, Color32::from_rgb(0, 102, 204))));
        // The time bar, which goes where it is pulled to.
        p.line_segment([pos2(x(at), inner.top()), pos2(x(at), inner.bottom())], Stroke::new(1.0, Color32::from_rgb(200, 60, 40)));
        let i = ((at / dt).round() as usize).min(v.len() - 1);
        p.circle_filled(pos2(x(at), y(v[i])), 3.0, Color32::from_rgb(200, 60, 40));
        p.text(inner.right_top() + vec2(-4.0, 0.0), Align2::RIGHT_TOP, format!("{} {unit}", num(v[i])), FontId::proportional(12.0), Color32::from_rgb(200, 60, 40));
        if let Some(q) = res.interact_pointer_pos().filter(|_| res.dragged() || res.clicked()) {
            to = Some((((q.x - inner.left()) / inner.width()) as f64).clamp(0.0, 1.0) * duration);
        }
    });
    if let Some(a) = cad.asm.as_mut().filter(|_| open) {
        a.motion.ui.plots = Some(plots);
    }
    if let Some(t) = to {
        super::motion::goto(cad, t);
    }
}

// ---- for programs ----

/// Make the study in front a Motion Analysis, or an animation again.
pub fn set_physics(cad: &mut Cad, p: Option<Physics>) {
    if cad.asm.as_ref().is_some_and(|a| a.study().is_none()) {
        super::motion::create(cad);
    }
    edit(cad, |asm, _| if let Some(s) = study_mut(asm) { s.physics = p });
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn add_force(cad: &mut Cad, mut f: Force) -> Result<String, String> {
    if cad.asm.as_ref().is_some_and(|a| a.study().is_none()) {
        super::motion::create(cad);
    }
    let Some(asm) = cad.asm.as_ref() else { return Err("Forces are in the motion studies of assemblies.".into()) };
    if f.on.comp.is_none() || asm.geom(&f.on).and_then(|g| axis_of(&g)).is_none() {
        return Err("A force needs a flat or round face, or an edge, of a component.".into());
    }
    let mut name = String::new();
    edit(cad, |asm, _| {
        f.id = asm.a.new_id();
        f.name = asm.a.new_name(if f.turn { "Torque" } else { "Force" });
        name = f.name.clone();
        if let Some(s) = study_mut(asm) {
            s.forces.push(f);
            s.physics.get_or_insert_default();
        }
    });
    Ok(name)
}

/// What the calculated movement took: each curve but the places, with its
/// unit, the most, when that is, and its values at some times.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // Only the desktop uses it.
pub fn took(cad: &Cad, times: &[f64]) -> Vec<(String, &'static str, f64, f64, Vec<f64>)> {
    let Some((asm, k)) = cad.asm.as_ref().and_then(|a| Some((a, known(a)?))) else { return vec![] };
    let Some(s) = asm.study().filter(|s| s.physics.is_some()) else { return vec![] };
    let dt = s.duration / s.frames() as f64;
    curves(asm).into_iter().filter(|c| !matches!(c.0, Curve::Place(..) | Curve::Length(_))).filter_map(|(c, name)| {
        let v = values(asm, &k, c);
        let (i, most) = v.iter().copied().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
        let at = times.iter().map(|t| {
            let x = (t / dt).clamp(0.0, (v.len() - 1) as f64);
            let i = (x as usize).min(v.len().saturating_sub(2));
            v[i] + (v[(i + 1).min(v.len() - 1)] - v[i]) * (x - i as f64)
        }).collect();
        Some((name, unit(asm, c), most, i as f64 * dt, at))
    }).collect()
}
