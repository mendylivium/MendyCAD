//! Gear Generator, a plugin of Mendy CAD: the steps that model a gear.
//!
//! Every gear is made of ordinary features (sketches, extrusions, lofts, a
//! sweep along a helix), so the part keeps its feature tree. The gear's
//! axis is Z; it stands on the Front plane and grows towards +Z.
//!
//! Involute teeth: the flank at radius ρ ≥ the base radius lies at
//! θ(ρ) = ψ + inv(α) − inv(acos(r_b / ρ)) from the middle of the tooth,
//! where ψ is half the tooth's angle on the pitch circle and inv(a) = tan a − a.
//! Below the base circle the flank goes on straight down to the root.

use std::f64::consts::PI;

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Spur,
    Helical,
    Herringbone,
    Internal,
    Rack,
    Bevel,
    Worm,
    WormWheel,
}

impl Kind {
    pub const ALL: [(Kind, &'static str); 8] = [
        (Kind::Spur, "Spur"),
        (Kind::Helical, "Helical"),
        (Kind::Herringbone, "Herringbone"),
        (Kind::Internal, "Internal (Ring)"),
        (Kind::Rack, "Rack"),
        (Kind::Bevel, "Straight Bevel"),
        (Kind::Worm, "Worm"),
        (Kind::WormWheel, "Worm Wheel"),
    ];

    fn title(self) -> &'static str {
        match self {
            Kind::Spur => "Spur Gear",
            Kind::Helical => "Helical Gear",
            Kind::Herringbone => "Herringbone Gear",
            Kind::Internal => "Internal Gear",
            Kind::Rack => "Gear Rack",
            Kind::Bevel => "Bevel Gear",
            Kind::Worm => "Worm",
            Kind::WormWheel => "Worm Wheel",
        }
    }
}

/// What the user asked for (lengths in mm, angles in degrees).
#[derive(Clone, Debug)]
pub struct Gear {
    pub kind: Kind,
    pub module: f64,
    pub teeth: u32,
    pub pressure_deg: f64,
    pub width: f64,
    pub helix_deg: f64,
    pub right_hand: bool,
    pub shift: f64,
    pub bore: f64,
    pub mate_teeth: u32,
    pub starts: u32,
    pub worm_diameter: f64,
    pub worm_length: f64,
    pub rim: f64,
    pub backing: f64,
}

impl Default for Gear {
    fn default() -> Gear {
        Gear { kind: Kind::Spur, module: 2.0, teeth: 20, pressure_deg: 20.0, width: 20.0, helix_deg: 20.0, right_hand: true, shift: 0.0, bore: 10.0, mate_teeth: 20, starts: 1, worm_diameter: 20.0, worm_length: 60.0, rim: 0.0, backing: 0.0 }
    }
}

impl Gear {
    /// From the inputs Mendy sends (ids as in plugin.json); missing ones keep their defaults.
    pub fn from_inputs(v: &Value) -> Result<Gear, String> {
        let mut g = Gear::default();
        let num = |k: &str, d: f64| v[k].as_f64().unwrap_or(d);
        if let Some(t) = v["type"].as_str() {
            g.kind = Kind::ALL.iter().find(|k| k.1.eq_ignore_ascii_case(t)).map(|k| k.0).ok_or_else(|| format!("There is no gear type \"{t}\"."))?;
        }
        g.module = num("module", g.module);
        g.teeth = num("teeth", g.teeth as f64).round().max(0.0) as u32;
        g.pressure_deg = num("pressure_angle", g.pressure_deg);
        g.width = num("face_width", g.width);
        g.helix_deg = num("helix_angle", g.helix_deg);
        g.right_hand = v["hand"].as_str().is_none_or(|h| !h.eq_ignore_ascii_case("left"));
        g.shift = num("profile_shift", g.shift);
        g.bore = num("bore", g.bore);
        g.mate_teeth = num("mate_teeth", g.mate_teeth as f64).round().max(0.0) as u32;
        g.starts = num("starts", g.starts as f64).round().max(0.0) as u32;
        g.worm_diameter = num("worm_diameter", g.worm_diameter);
        g.worm_length = num("worm_length", g.worm_length);
        g.rim = num("rim", g.rim);
        g.backing = num("backing", g.backing);
        g.check()?;
        Ok(g)
    }

    fn check(&self) -> Result<(), String> {
        let m = self.module;
        if !(m >= 0.05 && m <= 100.0) {
            return Err("The module must be between 0.05 and 100 mm.".into());
        }
        let least = match self.kind {
            Kind::Rack => 1,
            Kind::Worm => 0,
            _ => 6,
        };
        if self.kind != Kind::Worm && (self.teeth < least || self.teeth > 400) {
            return Err(format!("A {} needs {least} to 400 teeth.", self.kind.title().to_lowercase()));
        }
        if !(self.pressure_deg >= 10.0 && self.pressure_deg <= 35.0) {
            return Err("The pressure angle must be between 10° and 35°.".into());
        }
        if self.kind != Kind::Worm && !(self.width > 0.0) {
            return Err("The face width must be more than 0.".into());
        }
        if matches!(self.kind, Kind::Helical | Kind::Herringbone) && !(self.helix_deg > 0.0 && self.helix_deg <= 45.0) {
            return Err("The helix angle must be more than 0° and at most 45°.".into());
        }
        if !(self.shift >= -0.8 && self.shift <= 1.0) {
            return Err("The profile shift must be between -0.8 and 1.".into());
        }
        if matches!(self.kind, Kind::Worm | Kind::WormWheel) {
            if !(1..=6).contains(&self.starts) {
                return Err("A worm has 1 to 6 starts.".into());
            }
            if !(self.worm_diameter > 2.5 * m) {
                return Err(format!("The worm's pitch diameter must be more than {} mm (2.5 modules).", fmt(2.5 * m)));
            }
        }
        if self.kind == Kind::Worm && !(self.worm_length > m) {
            return Err("The worm must be longer than one module.".into());
        }
        if self.kind == Kind::Bevel && !(6..=400).contains(&self.mate_teeth) {
            return Err("The mating bevel gear needs 6 to 400 teeth.".into());
        }
        if self.bore < 0.0 {
            return Err("The bore cannot be less than 0.".into());
        }
        Ok(())
    }
}

/// The part: its name and the steps (Mendy's modelling commands) that make it.
pub struct Part {
    pub name: String,
    pub steps: Vec<Value>,
    /// Sizes worth telling, like the pitch diameter.
    pub notes: Vec<String>,
}

fn fmt(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn inv(a: f64) -> f64 {
    a.tan() - a
}

fn polar(r: f64, a: f64) -> [f64; 2] {
    let p = [r * a.cos(), r * a.sin()];
    // Short numbers, the same for the same point.
    p.map(|v| (v * 1e6).round() / 1e6)
}

fn step(tool: &str, args: Value) -> Value {
    json!({ "tool": tool, "args": args })
}

fn line(a: [f64; 2], b: [f64; 2]) -> Value {
    json!({ "type": "line", "from": a, "to": b })
}

fn arc(start: [f64; 2], end: [f64; 2]) -> Value {
    json!({ "type": "arc", "center": [0.0, 0.0], "start": start, "end": end })
}

fn spline(points: Vec<[f64; 2]>) -> Value {
    json!({ "type": "spline", "points": points })
}

fn circle(d: f64) -> Value {
    json!({ "type": "circle", "center": [0.0, 0.0], "diameter": d })
}

/// The radii and angles of a toothed outline.
#[derive(Clone, Copy, Debug)]
struct Teeth {
    z: u32,
    /// Base, tip and root radii.
    rb: f64,
    ra: f64,
    rf: f64,
    /// Half the angle of a tooth (outside) or of a space (inside) on the pitch circle.
    psi: f64,
    /// The pressure angle in the plane of the outline.
    alpha: f64,
    /// The whole outline turned by this.
    rot: f64,
    /// Material outside (an internal gear): the outline goes round the spaces.
    inside: bool,
}

impl Teeth {
    /// Half the angle of a tooth (or space) at radius ρ.
    fn theta(&self, rho: f64) -> f64 {
        let r = rho.max(self.rb);
        self.psi + inv(self.alpha) - inv((self.rb / r).min(1.0).acos())
    }

    fn scaled(&self, k: f64) -> Teeth {
        Teeth { rb: self.rb * k, ra: self.ra * k, rf: self.rf * k, ..*self }
    }

    fn turned(&self, a: f64) -> Teeth {
        Teeth { rot: self.rot + a, ..*self }
    }

    /// Where the flank stops so that a land of `land` is left (the tooth
    /// would end in a point further out).
    fn last_radius(&self, from: f64, to: f64, land: f64) -> f64 {
        if self.theta(to) * to >= land / 2.0 {
            return to;
        }
        let (mut lo, mut hi) = (from, to);
        for _ in 0..60 {
            let mid = (lo + hi) / 2.0;
            if self.theta(mid) * mid >= land / 2.0 { lo = mid } else { hi = mid }
        }
        lo
    }

    /// The closed outline, as sketch entities.
    fn outline(&self, land: f64) -> Vec<Value> {
        let n = self.z as usize;
        let pitch = 2.0 * PI / self.z as f64;
        // The flank runs from `low` (where the involute starts) to `high`.
        let (inner, outer) = if self.inside { (self.ra, self.rf) } else { (self.rf, self.ra) };
        let low = inner.max(self.rb);
        let high = self.last_radius(low, outer, land);
        let samples = 9;
        let radii: Vec<f64> = (0..samples).map(|i| low + (high - low) * i as f64 / (samples - 1) as f64).collect();
        let t_low = self.theta(low);
        let t_high = self.theta(high);
        let straight = inner < self.rb;
        let mut e = vec![];
        for k in 0..n {
            let c = self.rot + pitch * k as f64;
            let next = self.rot + pitch * ((k + 1) % n) as f64;
            // A tooth (or, inside, a space): up one flank, over the tip, down the other; then the root to the next.
            if straight {
                e.push(line(polar(inner, c - t_low), polar(low, c - t_low)));
            }
            e.push(spline(radii.iter().map(|&r| polar(r, c - self.theta(r))).collect()));
            e.push(arc(polar(high, c - t_high), polar(high, c + t_high)));
            e.push(spline(radii.iter().rev().map(|&r| polar(r, c + self.theta(r))).collect()));
            if straight {
                e.push(line(polar(low, c + t_low), polar(inner, c + t_low)));
            }
            e.push(arc(polar(inner, c + t_low), polar(inner, next - t_low)));
        }
        e
    }
}

/// The teeth of an outside gear with `z` teeth, transverse module `mt`,
/// transverse pressure angle `alpha`, profile shift `x` (in normal modules
/// `mn`) and tip and root heights `ha`, `hf` (in modules).
fn outside(z: u32, mt: f64, mn: f64, alpha: f64, alpha_n: f64, x: f64, ha: f64, hf: f64) -> Teeth {
    let r = mt * z as f64 / 2.0;
    // Tooth thickness on the pitch circle (transverse).
    let s = mt * PI / 2.0 + 2.0 * x * mn * alpha_n.tan();
    Teeth { z, rb: r * alpha.cos(), ra: r + mn * (ha + x), rf: r - mn * (hf - x), psi: s / (2.0 * r), alpha, rot: 0.0, inside: false }
}

struct Steps {
    list: Vec<Value>,
    /// Planes and curves, hidden when the gear is done.
    hide: Vec<String>,
}

impl Steps {
    fn add(&mut self, tool: &str, args: Value) {
        self.list.push(step(tool, args));
    }

    fn plane(&mut self, name: &str, offset: f64) {
        self.add("reference_plane", json!({ "base": "front", "offset": offset, "name": name }));
        self.hide.push(name.to_string());
    }

    fn sketch(&mut self, name: &str, plane: Value, entities: Vec<Value>) {
        self.add("create_sketch", json!({ "plane": plane, "entities": entities, "name": name }));
    }

    fn extrude(&mut self, name: &str, sketch: &str, depth: f64) {
        self.add("extrude", json!({ "sketch": sketch, "depth": depth, "name": name }));
    }

    /// A round hole along the axis, through all.
    fn bore(&mut self, d: f64, room: f64) {
        if d <= 0.0 {
            return;
        }
        let d = d.min(room);
        self.sketch("Bore Sketch", json!("front"), vec![circle(d)]);
        self.add("extrude", json!({ "sketch": "Bore Sketch", "end": "through_all", "reverse": true, "cut": true, "name": "Bore" }));
    }

    /// Sections of `teeth` along Z at `at` (each turned by its angle), lofted.
    fn loft(&mut self, name: &str, sections: &[(f64, Teeth)], land: f64, ruled: bool) {
        let mut names = vec![];
        for (i, (z, t)) in sections.iter().enumerate() {
            let s = format!("{name} Section {}", i + 1);
            let plane = if z.abs() < 1e-9 {
                json!("front")
            } else {
                let p = format!("{s} Plane");
                self.plane(&p, *z);
                json!({ "feature": p })
            };
            self.sketch(&s, plane, t.outline(land));
            names.push(s);
        }
        self.add("add_feature", json!({ "kind": { "Loft": { "sketches": names, "cut": false, "ruled": ruled } }, "name": name }));
    }

    fn finish(&mut self) {
        for n in std::mem::take(&mut self.hide) {
            self.add("show_feature", json!({ "name": n, "visible": false }));
        }
        self.add("set_appearance", json!({ "material": "Alloy Steel" }));
        self.add("set_appearance", json!({ "appearance": "brushed steel" }));
    }
}

/// The steps that make the gear.
pub fn generate(g: &Gear) -> Result<Part, String> {
    let m = g.module;
    let alpha_n = g.pressure_deg.to_radians();
    let mut s = Steps { list: vec![], hide: vec![] };
    let mut notes = vec![];
    let land = 0.25 * m;
    let z = g.teeth;
    let name;
    match g.kind {
        Kind::Spur => {
            let t = outside(z, m, m, alpha_n, alpha_n, g.shift, 1.0, 1.25);
            s.sketch("Gear Profile", json!("front"), t.outline(land));
            s.extrude("Gear", "Gear Profile", g.width);
            s.bore(g.bore, 1.6 * t.rf);
            notes.push(format!("Pitch diameter {} mm, outside diameter {} mm", fmt(m * z as f64), fmt(2.0 * t.ra)));
            name = format!("Spur Gear m{} z{z}", fmt(m));
        }
        Kind::Helical | Kind::Herringbone => {
            let beta = g.helix_deg.to_radians();
            let mt = m / beta.cos();
            let alpha_t = (alpha_n.tan() / beta.cos()).atan();
            let t = outside(z, mt, m, alpha_t, alpha_n, g.shift, 1.0, 1.25);
            let r = mt * z as f64 / 2.0;
            let hand = if g.right_hand { 1.0 } else { -1.0 };
            // A tooth turns by z·tan β / r over a length z of the gear.
            let turn = |h: f64| hand * h * beta.tan() / r;
            if g.kind == Kind::Helical {
                let n = sections(turn(g.width).abs());
                let at: Vec<(f64, Teeth)> = (0..n).map(|i| { let h = g.width * i as f64 / (n - 1) as f64; (h, t.turned(turn(h))) }).collect();
                s.loft("Gear", &at, land, false);
            } else {
                let half = g.width / 2.0;
                let n = sections(turn(half).abs());
                let a: Vec<(f64, Teeth)> = (0..n).map(|i| { let h = half * i as f64 / (n - 1) as f64; (h, t.turned(turn(h))) }).collect();
                let b: Vec<(f64, Teeth)> = (0..n).map(|i| { let h = half * i as f64 / (n - 1) as f64; (half + h, t.turned(turn(half - h))) }).collect();
                s.loft("Gear Half 1", &a, land, false);
                s.loft("Gear Half 2", &b, land, false);
            }
            s.bore(g.bore, 1.6 * t.rf);
            notes.push(format!("Pitch diameter {} mm (transverse module {}), outside diameter {} mm", fmt(2.0 * r), fmt(mt), fmt(2.0 * t.ra)));
            name = format!("{} m{} z{z} {}° {}", g.kind.title(), fmt(m), fmt(g.helix_deg), if g.right_hand { "RH" } else { "LH" });
        }
        Kind::Internal => {
            let r = m * z as f64 / 2.0;
            // The spaces have the shape of an outside gear's teeth.
            let t = Teeth { z, rb: r * alpha_n.cos(), ra: r - m, rf: r + 1.25 * m, psi: PI / (2.0 * z as f64), alpha: alpha_n, rot: 0.0, inside: true };
            let rim = if g.rim > 0.0 { g.rim } else { (2.5 * m).max(3.0) };
            let outer = 2.0 * (t.rf + rim);
            let mut e = vec![circle(outer)];
            e.extend(t.outline(land));
            s.sketch("Gear Profile", json!("front"), e);
            s.extrude("Ring Gear", "Gear Profile", g.width);
            notes.push(format!("Pitch diameter {} mm, inside (tip) diameter {} mm, outside diameter {} mm", fmt(2.0 * r), fmt(2.0 * t.ra), fmt(outer)));
            name = format!("Internal Gear m{} z{z}", fmt(m));
        }
        Kind::Rack => {
            let p = PI * m;
            let back = if g.backing > 0.0 { g.backing } else { 2.0 * m };
            let (top, bottom) = (m, -1.25 * m);
            let (w_top, w_bot) = (p / 4.0 - top * alpha_n.tan(), p / 4.0 - bottom * alpha_n.tan());
            let mut pts = vec![[0.0, bottom]];
            for k in 0..z {
                let c = p * (k as f64 + 0.5);
                pts.extend([[c - w_bot, bottom], [c - w_top, top], [c + w_top, top], [c + w_bot, bottom]]);
            }
            let len = p * z as f64;
            pts.extend([[len, bottom], [len, bottom - back], [0.0, bottom - back]]);
            let pts: Vec<[f64; 2]> = pts.into_iter().map(|q| q.map(|v| (v * 1e6).round() / 1e6)).collect();
            s.sketch("Rack Profile", json!("front"), vec![json!({ "type": "polyline", "points": pts, "closed": true })]);
            s.extrude("Rack", "Rack Profile", g.width);
            notes.push(format!("Pitch line at y = 0, pitch {} mm, length {} mm", fmt(p), fmt(len)));
            name = format!("Gear Rack m{} {z} teeth", fmt(m));
        }
        Kind::Bevel => {
            // Shafts at 90°: the pitch cone's angle and its length to the apex.
            let delta = (z as f64).atan2(g.mate_teeth as f64);
            let r = m * z as f64 / 2.0;
            let cone = r / delta.sin();
            let face = g.width.min(cone / 3.0);
            if face < g.width {
                notes.push(format!("Face width cut to {} mm, a third of the cone's length", fmt(face)));
            }
            let t = outside(z, m, m, alpha_n, alpha_n, 0.0, 1.0, 1.25);
            // Straight teeth narrow towards the apex: the small end is the big one made smaller.
            let k = (cone - face) / cone;
            let at = [(0.0, t), (face * delta.cos(), t.scaled(k))];
            s.loft("Gear", &at, land, true);
            s.bore(g.bore, 1.6 * t.rf * k);
            notes.push(format!("Pitch diameter {} mm, pitch cone {}°, cone length {} mm, for a mate of {} teeth at 90°", fmt(2.0 * r), fmt(delta.to_degrees()), fmt(cone), g.mate_teeth));
            name = format!("Bevel Gear m{} z{z}-{}", fmt(m), g.mate_teeth);
        }
        Kind::Worm => {
            let d1 = g.worm_diameter;
            let lead = PI * m * g.starts as f64;
            let gamma = (lead / (PI * d1)).atan();
            let (ra, rf) = (d1 / 2.0 + m, d1 / 2.0 - 1.25 * m);
            let len = g.worm_length;
            // A blank as big as the tips (with the bore in its sketch), and
            // the space between the threads cut along a helix: a sweep cut
            // goes through where a swept thread would not merge.
            let mut blank = vec![circle(2.0 * ra)];
            if g.bore > 0.0 {
                blank.push(circle(g.bore.min(1.6 * rf)));
            }
            s.sketch("Blank Sketch", json!("front"), blank);
            s.extrude("Blank", "Blank Sketch", len);
            // The space's half width at a height h above the pitch line is πm/4 + h·tan α.
            let half = |h: f64| PI * m / 4.0 + h * alpha_n.tan();
            let (h_in, h_out) = (-1.25 * m, 1.5 * m);
            let r1 = d1 / 2.0;
            // The groove is cut along a helix from a lead before the start to
            // a lead past the end, so that it runs out. Another start is the
            // same groove moved along by the axial pitch.
            let turns = (len + 2.0 * lead) / lead;
            for start in 0..g.starts {
                let n = start + 1;
                let z0 = -lead + start as f64 * PI * m;
                let plane = format!("Helix Plane {n}");
                s.plane(&plane, z0);
                let circle_name = format!("Helix Circle {n}");
                s.sketch(&circle_name, json!({ "feature": plane }), vec![circle(d1)]);
                let path = format!("Thread Path {n}");
                s.add("add_feature", json!({ "kind": { "Helix": { "sketch": circle_name, "pitch": lead, "revolutions": turns, "start_deg": 0.0, "reverse": false, "clockwise": !g.right_hand } }, "name": path }));
                s.hide.push(path.clone());
                // On the Top plane the sketch's y is −Z.
                let prof = [[r1 + h_in, -(z0 - half(h_in))], [r1 + h_out, -(z0 - half(h_out))], [r1 + h_out, -(z0 + half(h_out))], [r1 + h_in, -(z0 + half(h_in))]];
                let prof: Vec<[f64; 2]> = prof.iter().map(|q| q.map(|v| (v * 1e6).round() / 1e6)).collect();
                let profile = format!("Groove Profile {n}");
                s.sketch(&profile, json!("top"), vec![json!({ "type": "polyline", "points": prof, "closed": true })]);
                s.add("add_feature", json!({ "kind": { "Sweep": { "profile": profile, "path": path, "cut": true } }, "name": format!("Thread {n}") }));
            }
            notes.push(format!("Pitch diameter {} mm, lead {} mm, lead angle {}°", fmt(d1), fmt(lead), fmt(gamma.to_degrees())));
            name = format!("Worm m{} {}-start {}", fmt(m), g.starts, if g.right_hand { "RH" } else { "LH" });
        }
        Kind::WormWheel => {
            let d1 = g.worm_diameter;
            let lead = PI * m * g.starts as f64;
            let gamma = (lead / (PI * d1)).atan();
            // A helical gear whose helix is the worm's lead angle, its transverse module the worm's axial one.
            let mn = m * gamma.cos();
            let t = outside(z, m, mn, alpha_n, alpha_n, 0.0, 2.0 * m / mn, 1.25 * m / mn);
            let r = m * z as f64 / 2.0;
            let hand = if g.right_hand { 1.0 } else { -1.0 };
            let turn = |h: f64| hand * h * gamma.tan() / r;
            let n = sections(turn(g.width).abs());
            let at: Vec<(f64, Teeth)> = (0..n).map(|i| { let h = g.width * i as f64 / (n - 1) as f64; (h, t.turned(turn(h))) }).collect();
            s.loft("Gear", &at, land, false);
            // The throat: the worm's tip, turned round the wheel's axis.
            let a = (d1 + 2.0 * r) / 2.0;
            let throat = d1 / 2.0 - m;
            let mid = g.width / 2.0;
            s.sketch("Throat Sketch", json!("right"), vec![
                json!({ "type": "circle", "center": [-mid, a], "diameter": 2.0 * throat }),
                json!({ "type": "line", "from": [10.0, 0.0], "to": [-g.width - 10.0, 0.0], "construction": true }),
            ]);
            s.add("revolve", json!({ "sketch": "Throat Sketch", "cut": true, "name": "Throat" }));
            s.bore(g.bore, 1.6 * t.rf);
            notes.push(format!("Pitch diameter {} mm, centre distance to the worm {} mm, lead angle {}°", fmt(2.0 * r), fmt(a), fmt(gamma.to_degrees())));
            name = format!("Worm Wheel m{} z{z} {}", fmt(m), if g.right_hand { "RH" } else { "LH" });
        }
    }
    s.finish();
    Ok(Part { name, steps: s.list, notes })
}

/// Enough sections for a loft that turns by `turn` radians.
fn sections(turn: f64) -> usize {
    (3 + (turn / 6f64.to_radians()).ceil() as usize).min(12)
}

/// The answer to Mendy: the part, or what was wrong.
pub fn answer(request: &Value) -> Value {
    match Gear::from_inputs(&request["inputs"]).and_then(|g| generate(&g)) {
        Ok(p) => json!({ "ok": true, "message": format!("{}. {}", p.name, p.notes.join(". ")), "part": { "name": p.name, "steps": p.steps } }),
        Err(e) => json!({ "error": e }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ends(e: &Value) -> ([f64; 2], [f64; 2]) {
        let p = |v: &Value| [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()];
        match e["type"].as_str().unwrap() {
            "line" => (p(&e["from"]), p(&e["to"])),
            "arc" => (p(&e["start"]), p(&e["end"])),
            "spline" => {
                let a = e["points"].as_array().unwrap();
                (p(&a[0]), p(a.last().unwrap()))
            }
            t => panic!("{t}"),
        }
    }

    /// Each entity ends where the next begins, and the last where the first begins.
    fn closed(e: &[Value]) {
        for i in 0..e.len() {
            let (_, b) = ends(&e[i]);
            let (a, _) = ends(&e[(i + 1) % e.len()]);
            assert_eq!(a, b, "gap after entity {i}");
        }
    }

    #[test]
    fn outlines_are_closed() {
        for (z, x) in [(6, 0.5), (12, 0.0), (20, 0.0), (40, 0.3), (100, -0.2)] {
            let t = outside(z, 2.0, 2.0, 20f64.to_radians(), 20f64.to_radians(), x, 1.0, 1.25);
            closed(&t.outline(0.5));
            closed(&t.turned(0.3).outline(0.5));
        }
        let r = 2.0 * 40.0 / 2.0;
        let a = 20f64.to_radians();
        let t = Teeth { z: 40, rb: r * a.cos(), ra: r - 2.0, rf: r + 2.5, psi: PI / 80.0, alpha: a, rot: 0.0, inside: true };
        closed(&t.outline(0.5));
    }

    #[test]
    fn a_tooth_is_half_the_pitch_thick_on_the_pitch_circle() {
        let t = outside(20, 3.0, 3.0, 20f64.to_radians(), 20f64.to_radians(), 0.0, 1.0, 1.25);
        let r = 30.0;
        let thick = 2.0 * t.theta(r) * r;
        assert!((thick - 3.0 * PI / 2.0).abs() < 1e-9, "{thick}");
        // Thinner at the tip, thicker lower down.
        assert!(t.theta(t.ra) < t.theta(r) && t.theta(t.rb) > t.theta(r));
    }

    #[test]
    fn every_kind_makes_steps() {
        for (k, label) in Kind::ALL {
            let v = json!({ "type": label, "teeth": 24, "module": 1.5 });
            let a = answer(&json!({ "inputs": v }));
            assert_eq!(a["ok"], true, "{label}: {a}");
            let steps = a["part"]["steps"].as_array().unwrap();
            assert!(steps.len() >= 3, "{k:?}");
        }
        assert!(answer(&json!({ "inputs": { "module": 0 } }))["error"].is_string());
        assert!(answer(&json!({ "inputs": { "type": "Spur", "teeth": 3 } }))["error"].is_string());
    }
}
