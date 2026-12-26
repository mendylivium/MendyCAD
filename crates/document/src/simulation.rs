//! Simulation studies kept with a model: what holds it, what pushes on it,
//! and how its materials behave.

use crate::document::FaceRef;
use glam::DVec3;
use serde::{Deserialize, Serialize};

/// How a material behaves: GPa, a ratio, MPa, MPa, 1e-6 a degree, W/(m K),
/// J/(kg K). A strength of 0: none is known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mechanics {
    pub elastic: f64,
    pub poisson: f64,
    pub yields: f64,
    pub tensile: f64,
    pub expansion: f64,
    pub conductivity: f64,
    pub heat: f64,
}

/// By the names of [`crate::extra::MATERIALS`]: usual values of handbooks.
const MECHANICS: [(&str, [f64; 7]); 28] = [
    ("Plain Carbon Steel", [210.0, 0.28, 220.6, 399.8, 13.0, 43.0, 440.0]),
    ("AISI 1020 Steel", [200.0, 0.29, 351.6, 420.5, 15.0, 47.0, 420.0]),
    ("Alloy Steel", [210.0, 0.28, 620.4, 723.8, 13.0, 50.0, 460.0]),
    ("AISI 304 Stainless", [190.0, 0.29, 206.8, 517.0, 18.0, 16.0, 500.0]),
    ("Cast Iron", [120.0, 0.28, 0.0, 200.0, 12.0, 45.0, 510.0]),
    ("6061 Aluminum", [69.0, 0.33, 275.0, 310.0, 24.0, 167.0, 896.0]),
    ("Brass", [100.0, 0.33, 239.7, 478.4, 18.0, 110.0, 390.0]),
    ("Copper", [110.0, 0.37, 33.3, 210.0, 24.0, 390.0, 390.0]),
    ("Titanium Ti-6Al-4V", [114.0, 0.34, 880.0, 950.0, 8.6, 6.7, 526.0]),
    ("ABS", [2.0, 0.39, 30.0, 38.0, 90.0, 0.23, 1386.0]),
    ("PLA", [3.5, 0.36, 50.0, 55.0, 68.0, 0.13, 1800.0]),
    ("PETG", [2.1, 0.38, 47.0, 50.0, 60.0, 0.2, 1200.0]),
    ("Nylon", [2.6, 0.34, 60.0, 75.0, 80.0, 0.25, 1600.0]),
    ("Acrylic", [3.0, 0.35, 45.0, 73.0, 70.0, 0.21, 1500.0]),
    ("Oak", [11.0, 0.35, 50.0, 90.0, 5.0, 0.17, 2400.0]),
    ("A356-T6 Cast Aluminum", [72.4, 0.33, 165.0, 228.0, 21.0, 151.0, 963.0]),
    ("Ductile Iron", [169.0, 0.29, 276.0, 414.0, 11.0, 36.0, 460.0]),
    ("Gray Cast Iron", [100.0, 0.27, 0.0, 250.0, 11.0, 48.0, 490.0]),
    ("Cast Alloy Steel", [190.0, 0.26, 241.3, 448.1, 15.0, 38.0, 440.0]),
    ("Cast Carbon Steel", [200.0, 0.32, 248.2, 482.5, 12.0, 30.0, 500.0]),
    ("AISI 4140 Steel", [205.0, 0.29, 655.0, 1020.0, 12.3, 42.6, 473.0]),
    ("20MnCr5 Case-Hardening Steel", [210.0, 0.28, 685.0, 980.0, 12.0, 42.0, 460.0]),
    ("Leaded Bronze", [76.0, 0.35, 110.0, 220.0, 18.5, 47.0, 376.0]),
    ("Polycarbonate", [2.3, 0.37, 62.0, 66.0, 68.0, 0.2, 1200.0]),
    ("POM (Acetal)", [2.8, 0.35, 65.0, 68.0, 110.0, 0.31, 1470.0]),
    ("Natural Rubber", [0.005, 0.48, 0.0, 20.0, 220.0, 0.15, 1900.0]),
    ("Silicone Rubber", [0.003, 0.48, 0.0, 8.0, 250.0, 0.2, 1300.0]),
    ("Carbon Fiber Composite", [70.0, 0.1, 0.0, 600.0, 2.1, 5.0, 1000.0]),
];

pub fn mechanics(material: &str) -> Option<Mechanics> {
    let [elastic, poisson, yields, tensile, expansion, conductivity, heat] = MECHANICS.iter().find(|m| m.0 == material)?.1;
    Some(Mechanics { elastic, poisson, yields, tensile, expansion, conductivity, heat })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StudyKind {
    #[default]
    Static,
    Frequency,
    Buckling,
    Thermal,
    /// It falls on a hard floor.
    Drop,
    /// Air or water goes past.
    Airflow,
    /// How it can be made of less.
    Topology,
}

impl StudyKind {
    pub const ALL: [StudyKind; 7] = [StudyKind::Static, StudyKind::Frequency, StudyKind::Buckling, StudyKind::Thermal, StudyKind::Drop, StudyKind::Airflow, StudyKind::Topology];

    pub fn name(self) -> &'static str {
        match self {
            StudyKind::Static => "Static",
            StudyKind::Frequency => "Frequency",
            StudyKind::Buckling => "Buckling",
            StudyKind::Thermal => "Thermal",
            StudyKind::Drop => "Drop Test",
            StudyKind::Airflow => "Airflow",
            StudyKind::Topology => "Topology",
        }
    }
}

/// Which way a load or a held direction goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Toward {
    /// Square to each face, into it.
    #[default]
    Normal,
    X,
    Y,
    Z,
}

/// X, Y or Z, one way or the other.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Way {
    pub toward: Toward,
    pub reverse: bool,
}

/// From how high it falls (mm), or how fast it hits (m/s), and which side
/// goes first.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dropped {
    pub height: f64,
    pub speed: f64,
    pub by_speed: bool,
    pub way: Way,
}

impl Default for Dropped {
    fn default() -> Self {
        Dropped { height: 1000.0, speed: 5.0, by_speed: false, way: Way { toward: Toward::Y, reverse: true } }
    }
}

/// What blows past: m/s, and where to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wind {
    pub speed: f64,
    pub way: Way,
    #[serde(default)]
    pub water: bool,
}

impl Default for Wind {
    fn default() -> Self {
        Wind { speed: 10.0, way: Way { toward: Toward::X, reverse: false }, water: false }
    }
}

/// How much of the material stays, how thin it may get (mm, 0: as the mesh
/// allows), and across which planes through its middle both halves are alike.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Goal {
    pub keep: f64,
    #[serde(default)]
    pub thick: f64,
    #[serde(default)]
    pub alike: [bool; 3],
}

impl Default for Goal {
    fn default() -> Self {
        Goal { keep: 0.5, thick: 0.0, alike: [false; 3] }
    }
}

/// What an entry of a study is. Newtons, N m, MPa, degrees Celsius, W,
/// W/(m2 K), rpm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    Fixed,
    /// Flat faces that slide along themselves.
    Roller,
    /// Round faces that turn about their axis.
    Hinge,
    /// Round faces: away from the axis, around it, along it.
    Cylinder([bool; 3]),
    /// Moved by so much along X, Y and Z (mm; None: free).
    Moved([Option<f64>; 3]),
    Force { newtons: f64, toward: Toward, reverse: bool, each: bool },
    Pressure { mpa: f64, reverse: bool },
    Torque { nm: f64, reverse: bool },
    Bearing { newtons: f64, toward: Toward, reverse: bool },
    /// Times that of the earth.
    Gravity { times: f64, toward: Toward, reverse: bool },
    /// About the axis of a round face.
    Centrifugal { rpm: f64 },
    /// The whole model this warm, made at 20.
    Heated { celsius: f64 },
    Temperature { celsius: f64 },
    HeatPower { watts: f64 },
    HeatFlux { w_m2: f64 },
    Convection { w_m2k: f64, air: f64 },
    Radiation { emissivity: f64, around: f64 },
    /// Through two holes or more: tightened to so many newtons.
    Bolt { diameter: f64, newtons: f64 },
    /// Faces that stay when the part is made lighter.
    Kept,
}

impl What {
    pub fn name(&self) -> &'static str {
        match self {
            What::Fixed => "Fixed",
            What::Roller => "Roller/Slider",
            What::Hinge => "Fixed Hinge",
            What::Cylinder(_) => "On Cylindrical Faces",
            What::Moved(_) => "Prescribed Movement",
            What::Force { .. } => "Force",
            What::Pressure { .. } => "Pressure",
            What::Torque { .. } => "Torque",
            What::Bearing { .. } => "Bearing Load",
            What::Gravity { .. } => "Gravity",
            What::Centrifugal { .. } => "Centrifugal Force",
            What::Heated { .. } => "Temperature",
            What::Temperature { .. } => "Temperature",
            What::HeatPower { .. } => "Heat Power",
            What::HeatFlux { .. } => "Heat Flux",
            What::Convection { .. } => "Convection",
            What::Radiation { .. } => "Radiation",
            What::Bolt { .. } => "Bolt",
            What::Kept => "Kept Faces",
        }
    }

    pub fn holds(&self) -> bool {
        matches!(self, What::Fixed | What::Roller | What::Hinge | What::Cylinder(_) | What::Moved(_))
    }

    pub fn thermal(&self) -> bool {
        matches!(self, What::Temperature { .. } | What::HeatPower { .. } | What::HeatFlux { .. } | What::Convection { .. } | What::Radiation { .. })
    }

    /// It is on the whole model, not on faces.
    pub fn everywhere(&self) -> bool {
        matches!(self, What::Gravity { .. } | What::Heated { .. })
    }

    pub fn keeps(&self) -> bool {
        matches!(self, What::Kept)
    }

    /// It joins bodies.
    pub fn joins(&self) -> bool {
        matches!(self, What::Bolt { .. })
    }

    /// Its size, for the tree.
    pub fn size(&self) -> String {
        let n = |x: f64| { let s = format!("{x:.4}"); s.trim_end_matches('0').trim_end_matches('.').to_string() };
        match self {
            What::Force { newtons, .. } | What::Bearing { newtons, .. } => format!("{} N", n(*newtons)),
            What::Pressure { mpa, .. } => format!("{} MPa", n(*mpa)),
            What::Torque { nm, .. } => format!("{} N·m", n(*nm)),
            What::Gravity { times, .. } => format!("{} m/s²", n(times * 9.80665)),
            What::Centrifugal { rpm } => format!("{} rpm", n(*rpm)),
            What::Heated { celsius } | What::Temperature { celsius } => format!("{} °C", n(*celsius)),
            What::HeatPower { watts } => format!("{} W", n(*watts)),
            What::HeatFlux { w_m2 } => format!("{} W/m²", n(*w_m2)),
            What::Convection { w_m2k, .. } => format!("{} W/m²K", n(*w_m2k)),
            What::Bolt { diameter, newtons } => format!("M{}, {} N", n(*diameter), n(*newtons)),
            What::Radiation { emissivity, .. } => format!("ε {}", n(*emissivity)),
            _ => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    pub what: What,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub faces: Vec<FaceRef>,
    /// In an assembly: the component each face is of, in whose space it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comps: Vec<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
}

/// Bodies that touch: as one, or only touching.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Touching {
    #[default]
    Bonded,
    Free,
    /// They press on each other, rub, and can come apart.
    Contact,
}

/// Loads that come and go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fatigue {
    /// To and fro alike; else from nothing to the load and back.
    pub reversed: bool,
    /// Which of [`FINISHES`] the surface has.
    pub finish: usize,
}

/// Surfaces, and what they take off the strength (after Shigley).
pub const FINISHES: [(&str, (f64, f64)); 5] = [("Polished", (1.0, 0.0)), ("Ground", (1.58, -0.085)), ("Machined", (4.51, -0.265)), ("Hot-rolled", (57.7, -0.718)), ("As forged", (272.0, -0.995))];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Study {
    pub name: String,
    pub kind: StudyKind,
    #[serde(default)]
    pub items: Vec<Item>,
    /// How fine the mesh is: 1 usual, 2 with sides half as long.
    #[serde(default = "one")]
    pub fine: f64,
    /// How long the sides are (mm), if it is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(default)]
    pub touching: Touching,
    /// How many shapes a frequency or buckling study looks for.
    #[serde(default = "five")]
    pub modes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fatigue: Option<Fatigue>,
    /// How much bodies rub that only touch.
    #[serde(default = "fifth")]
    pub friction: f64,
    #[serde(default)]
    pub drop: Dropped,
    #[serde(default)]
    pub air: Wind,
    #[serde(default)]
    pub lighter: Goal,
}

fn fifth() -> f64 {
    0.2
}

fn one() -> f64 {
    1.0
}

fn five() -> usize {
    5
}

impl Study {
    pub fn new(name: &str, kind: StudyKind) -> Study {
        Study { name: name.into(), kind, items: vec![], fine: 1.0, size: None, touching: Touching::Bonded, modes: 5, fatigue: None, friction: 0.2, drop: Dropped::default(), air: Wind::default(), lighter: Goal::default() }
    }

    /// Force-1, Force-2...
    pub fn fresh_name(&self, what: &What) -> String {
        let base = what.name().split('/').next().unwrap();
        (1..).map(|n| format!("{base}-{n}")).find(|n| !self.items.iter().any(|i| i.name == *n)).unwrap()
    }
}

/// How often stress that comes and goes can be borne, after Shigley: `sa` the
/// half of its swing, `sm` its middle (MPa); `skin` is the finish of the
/// surface (a, b of a·Su^b). None: for ever.
pub fn cycles(m: &Mechanics, sa: f64, sm: f64, skin: (f64, f64), diameter: f64) -> Option<f64> {
    let su = m.tensile;
    if su <= 0.0 || sa <= 0.0 {
        return None;
    }
    if sm >= su {
        return Some(0.0);
    }
    // Iron and steel bear a small stress for ever; other metals wear out
    // under any (what they bear for 5e8 turns).
    let steel = m.elastic > 150.0;
    let raw = if steel { (0.5 * su).min(700.0) } else { (0.4 * su).min(130.0) };
    let ka = (skin.0 * su.powf(skin.1)).min(1.0);
    let kb = if diameter < 2.79 { 1.0 } else if diameter <= 51.0 { 1.24 * diameter.powf(-0.107) } else { 1.51 * diameter.min(254.0).powf(-0.157) };
    // 99 of 100 last.
    let se = raw * ka * kb * 0.814;
    // As if it went to and fro alike (Goodman).
    let s = sa / (1.0 - sm.max(0.0) / su);
    if s <= se && steel {
        return None;
    }
    // The part of the strength that is left after a thousand turns.
    let f = if su < 490.0 { 0.9 } else { (1.06 - 4.1e-4 * su + 1.5e-7 * su * su).clamp(0.75, 0.9) };
    if s >= f * su {
        return Some((1000.0f64).powf((su / s).ln() / (1.0 / f).ln()).min(1000.0));
    }
    let a = (f * su).powi(2) / se;
    let decades = if steel { 3.0 } else { 5e8f64.log10() - 3.0 };
    let b = -(f * su / se).log10() / decades;
    let a = if steel { a } else { f * su * 1000.0f64.powf(-b) };
    Some((s / a).powf(1.0 / b).min(1e12))
}

impl Toward {
    pub fn vector(self) -> Option<DVec3> {
        match self {
            Toward::Normal => None,
            Toward::X => Some(DVec3::X),
            Toward::Y => Some(DVec3::Y),
            Toward::Z => Some(DVec3::Z),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_material_behaves_somehow() {
        for m in crate::extra::MATERIALS {
            let k = mechanics(m.0).unwrap_or_else(|| panic!("{} has no stiffness", m.0));
            assert!(k.elastic > 0.0 && k.poisson < 0.5 && (k.yields <= k.tensile), "{}", m.0);
        }
    }

    #[test]
    fn a_study_is_kept() {
        let mut s = Study::new("Static 1", StudyKind::Static);
        let w = What::Force { newtons: 100.0, toward: Toward::Z, reverse: true, each: false };
        s.items.push(Item { name: s.fresh_name(&w), what: w, faces: vec![], comps: vec![], suppressed: false });
        assert_eq!(s.fresh_name(&w), "Force-2");
        assert_eq!(serde_json::from_str::<Study>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
    }

    #[test]
    fn cycles_fall_as_the_stress_grows() {
        // Shigley, example 6-2 and 6-9 in kind: 1050 steel, 630 MPa.
        let m = Mechanics { tensile: 630.0, ..mechanics("Plain Carbon Steel").unwrap() };
        assert_eq!(cycles(&m, 100.0, 0.0, (1.0, 0.0), 7.0), None);
        // Aluminium wears out in the end, and both curves meet at a thousand.
        let al = mechanics("6061 Aluminum").unwrap();
        let n = |s: f64| cycles(&al, s, 0.0, (1.0, 0.0), 2.0).unwrap();
        assert!(n(0.09 * al.tensile) > 1e8 && (n(0.89 * al.tensile) - 1000.0).abs() < 400.0, "{} {}", n(0.09 * al.tensile), n(0.89 * al.tensile));
        let at = |s| cycles(&m, s, 0.0, (1.0, 0.0), 7.0).unwrap();
        assert!(at(300.0) > at(400.0) && at(400.0) > at(500.0) && at(500.0) > 1e3 && at(300.0) < 1e6, "{} {} {}", at(300.0), at(400.0), at(500.0));
        // A pull that stays makes it worse.
        assert!(cycles(&m, 300.0, 100.0, (1.0, 0.0), 7.0).unwrap() < at(300.0));
    }
}
