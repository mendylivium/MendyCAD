//! Hardware: standard screws, bolts, nuts, washers, pins and bearings (ISO,
//! metric), as SolidWorks' Toolbox has them. Each is made as a part with
//! ordinary features, simplified as Toolbox makes them: smooth shanks with
//! a cosmetic thread.
//!
//! In its own space a piece stands along Z. What sits on the surface it is
//! placed on (its "seat") is at z = 0: the underside of a head, the bottom of
//! a nut, washer or bearing, or the top of a countersunk or set screw, which
//! lie flush.

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::document::{Document, EndCondition, ExtrudeParams, FaceRef, FeatureId, FeatureKind, PlaneRef, RevolveMore, StdPlane};
use crate::looks::{Appearance, Paint, Pattern, Target, Texture};
use crate::sketch::{EntityKind, Sketch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    SocketHeadCapScrew,
    ButtonHeadScrew,
    CountersunkScrew,
    HexBolt,
    HexScrew,
    SetScrew,
    HexNut,
    LockNut,
    Washer,
    LargeWasher,
    DowelPin,
    BallBearing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Screws,
    Nuts,
    Washers,
    Pins,
    Bearings,
}

impl Category {
    pub const ALL: [Category; 5] = [Category::Screws, Category::Nuts, Category::Washers, Category::Pins, Category::Bearings];

    pub fn label(self) -> &'static str {
        match self {
            Category::Screws => "Bolts and Screws",
            Category::Nuts => "Nuts",
            Category::Washers => "Washers",
            Category::Pins => "Pins",
            Category::Bearings => "Bearings",
        }
    }
}

impl Kind {
    pub const ALL: [Kind; 12] = [
        Kind::SocketHeadCapScrew,
        Kind::ButtonHeadScrew,
        Kind::CountersunkScrew,
        Kind::HexBolt,
        Kind::HexScrew,
        Kind::SetScrew,
        Kind::HexNut,
        Kind::LockNut,
        Kind::Washer,
        Kind::LargeWasher,
        Kind::DowelPin,
        Kind::BallBearing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::SocketHeadCapScrew => "Socket Head Cap Screw",
            Kind::ButtonHeadScrew => "Button Head Screw",
            Kind::CountersunkScrew => "Countersunk Screw",
            Kind::HexBolt => "Hex Bolt",
            Kind::HexScrew => "Hex Screw",
            Kind::SetScrew => "Set Screw",
            Kind::HexNut => "Hex Nut",
            Kind::LockNut => "Nylon Lock Nut",
            Kind::Washer => "Plain Washer",
            Kind::LargeWasher => "Large Washer",
            Kind::DowelPin => "Dowel Pin",
            Kind::BallBearing => "Deep Groove Ball Bearing",
        }
    }

    pub fn standard(self) -> &'static str {
        match self {
            Kind::SocketHeadCapScrew => "ISO 4762",
            Kind::ButtonHeadScrew => "ISO 7380",
            Kind::CountersunkScrew => "ISO 10642",
            Kind::HexBolt => "ISO 4014",
            Kind::HexScrew => "ISO 4017",
            Kind::SetScrew => "ISO 4026",
            Kind::HexNut => "ISO 4032",
            Kind::LockNut => "ISO 10511",
            Kind::Washer => "ISO 7089",
            Kind::LargeWasher => "ISO 7093",
            Kind::DowelPin => "ISO 8734",
            Kind::BallBearing => "ISO 15",
        }
    }

    /// A kind by its name, its standard, or a word of it ("socket head",
    /// "ISO 4762", "nut", "bearing").
    pub fn parse(text: &str) -> Option<Kind> {
        let t = text.trim().to_lowercase().replace(['_', '-'], " ");
        let t = t.trim();
        let exact = Kind::ALL.iter().copied().find(|k| k.label().to_lowercase() == t || k.standard().to_lowercase() == t || format!("{k:?}").to_lowercase() == t.replace(' ', ""));
        exact.or_else(|| {
            let words: Vec<&str> = t.split_whitespace().collect();
            Kind::ALL.iter().copied().find(|k| {
                let name = format!("{} {}", k.label(), k.standard()).to_lowercase();
                !words.is_empty() && words.iter().all(|w| name.contains(w.trim_end_matches('s')))
            })
        })
    }

    pub fn category(self) -> Category {
        match self {
            Kind::SocketHeadCapScrew | Kind::ButtonHeadScrew | Kind::CountersunkScrew | Kind::HexBolt | Kind::HexScrew | Kind::SetScrew => Category::Screws,
            Kind::HexNut | Kind::LockNut => Category::Nuts,
            Kind::Washer | Kind::LargeWasher => Category::Washers,
            Kind::DowelPin => Category::Pins,
            Kind::BallBearing => Category::Bearings,
        }
    }

    /// Screws and pins have a length to choose.
    pub fn has_length(self) -> bool {
        matches!(self.category(), Category::Screws | Category::Pins)
    }

    /// Lies flush with the surface it is put on (its seat faces out).
    pub fn flush(self) -> bool {
        matches!(self, Kind::CountersunkScrew | Kind::SetScrew)
    }

    /// A screw that goes into a hole, head first out.
    pub fn is_screw(self) -> bool {
        self.category() == Category::Screws
    }

    /// Sizes, from small to large.
    pub fn sizes(self) -> Vec<&'static str> {
        match self {
            Kind::DowelPin => PINS.iter().map(|p| p.0).collect(),
            Kind::BallBearing => BEARINGS.iter().map(|b| b.0).collect(),
            k => METRIC.iter().filter(|m| k.fits(m)).map(|m| m.name).collect(),
        }
    }

    fn fits(self, m: &Metric) -> bool {
        match self {
            Kind::SocketHeadCapScrew | Kind::HexNut | Kind::Washer => true,
            Kind::ButtonHeadScrew => m.d >= 3.0 && m.d <= 16.0,
            Kind::CountersunkScrew => m.d >= 3.0 && m.d <= 20.0,
            Kind::LockNut | Kind::LargeWasher | Kind::HexBolt | Kind::HexScrew | Kind::SetScrew => m.d >= 3.0,
            Kind::DowelPin | Kind::BallBearing => false,
        }
    }
}

/// A metric thread size and the sizes of the things made for it (mm).
struct Metric {
    name: &'static str,
    d: f64,
    pitch: f64,
    /// Socket head cap screw: head diameter, head height, hex key, socket depth.
    shcs: [f64; 4],
    /// Button head: head diameter, head height, hex key, socket depth.
    button: [f64; 4],
    /// Countersunk head: head diameter (as made, between ISO 10642's least
    /// and its theoretical size, so that it sits in a countersink of ISO
    /// 15065), hex key, socket depth.
    csk: [f64; 3],
    /// Hex head: across flats, head height.
    hex: [f64; 2],
    /// Set screw: hex key, socket depth.
    set: [f64; 2],
    /// Nut: across flats, height; lock nut height.
    nut: [f64; 3],
    /// Washer: hole, outside, thickness; large washer: the same.
    washer: [f64; 3],
    large: [f64; 3],
    /// Holes: tap drill, clearance close / normal / loose (ISO 273).
    holes: [f64; 4],
}

#[rustfmt::skip]
const METRIC: [Metric; 12] = [
    Metric { name: "M2", d: 2.0, pitch: 0.4, shcs: [3.8, 2.0, 1.5, 1.0], button: [0.0; 4], csk: [0.0; 3], hex: [4.0, 1.4], set: [0.9, 0.8], nut: [4.0, 1.6, 0.0], washer: [2.2, 5.0, 0.3], large: [0.0; 3], holes: [1.6, 2.2, 2.4, 2.6] },
    Metric { name: "M2.5", d: 2.5, pitch: 0.45, shcs: [4.5, 2.5, 2.0, 1.1], button: [0.0; 4], csk: [0.0; 3], hex: [5.0, 1.7], set: [1.3, 1.0], nut: [5.0, 2.0, 0.0], washer: [2.7, 6.0, 0.5], large: [0.0; 3], holes: [2.05, 2.7, 2.9, 3.1] },
    Metric { name: "M3", d: 3.0, pitch: 0.5, shcs: [5.5, 3.0, 2.5, 1.3], button: [5.7, 1.65, 2.0, 1.04], csk: [6.1, 2.0, 1.1], hex: [5.5, 2.0], set: [1.5, 1.2], nut: [5.5, 2.4, 4.0], washer: [3.2, 7.0, 0.5], large: [3.2, 9.0, 0.8], holes: [2.5, 3.2, 3.4, 3.6] },
    Metric { name: "M4", d: 4.0, pitch: 0.7, shcs: [7.0, 4.0, 3.0, 2.0], button: [7.6, 2.2, 2.5, 1.3], csk: [8.2, 2.5, 1.5], hex: [7.0, 2.8], set: [2.0, 1.5], nut: [7.0, 3.2, 5.0], washer: [4.3, 9.0, 0.8], large: [4.3, 12.0, 1.0], holes: [3.3, 4.3, 4.5, 4.8] },
    Metric { name: "M5", d: 5.0, pitch: 0.8, shcs: [8.5, 5.0, 4.0, 2.5], button: [9.5, 2.75, 3.0, 1.56], csk: [10.2, 3.0, 1.9], hex: [8.0, 3.5], set: [2.5, 2.0], nut: [8.0, 4.7, 5.0], washer: [5.3, 10.0, 1.0], large: [5.3, 15.0, 1.2], holes: [4.2, 5.3, 5.5, 5.8] },
    Metric { name: "M6", d: 6.0, pitch: 1.0, shcs: [10.0, 6.0, 5.0, 3.0], button: [10.5, 3.3, 4.0, 2.08], csk: [12.3, 4.0, 2.2], hex: [10.0, 4.0], set: [3.0, 2.0], nut: [10.0, 5.2, 6.0], washer: [6.4, 12.0, 1.6], large: [6.4, 18.0, 1.6], holes: [5.0, 6.4, 6.6, 7.0] },
    Metric { name: "M8", d: 8.0, pitch: 1.25, shcs: [13.0, 8.0, 6.0, 4.0], button: [14.0, 4.4, 5.0, 2.6], csk: [16.5, 5.0, 3.0], hex: [13.0, 5.3], set: [4.0, 3.0], nut: [13.0, 6.8, 8.0], washer: [8.4, 16.0, 1.6], large: [8.4, 24.0, 2.0], holes: [6.8, 8.4, 9.0, 10.0] },
    Metric { name: "M10", d: 10.0, pitch: 1.5, shcs: [16.0, 10.0, 8.0, 5.0], button: [17.5, 5.5, 6.0, 3.12], csk: [19.8, 6.0, 3.6], hex: [16.0, 6.4], set: [5.0, 4.0], nut: [16.0, 8.4, 10.0], washer: [10.5, 20.0, 2.0], large: [10.5, 30.0, 2.5], holes: [8.5, 10.5, 11.0, 12.0] },
    Metric { name: "M12", d: 12.0, pitch: 1.75, shcs: [18.0, 12.0, 10.0, 6.0], button: [21.0, 6.6, 8.0, 4.16], csk: [23.8, 8.0, 4.3], hex: [18.0, 7.5], set: [6.0, 4.8], nut: [18.0, 10.8, 12.0], washer: [13.0, 24.0, 2.5], large: [13.0, 37.0, 3.0], holes: [10.2, 13.0, 13.5, 14.5] },
    Metric { name: "M16", d: 16.0, pitch: 2.0, shcs: [24.0, 16.0, 14.0, 8.0], button: [28.0, 8.8, 10.0, 5.2], csk: [31.3, 10.0, 5.6], hex: [24.0, 10.0], set: [8.0, 6.4], nut: [24.0, 14.8, 16.0], washer: [17.0, 30.0, 3.0], large: [17.0, 50.0, 3.0], holes: [14.0, 17.0, 17.5, 18.5] },
    Metric { name: "M20", d: 20.0, pitch: 2.5, shcs: [30.0, 20.0, 17.0, 10.0], button: [0.0; 4], csk: [38.2, 12.0, 6.4], hex: [30.0, 12.5], set: [10.0, 8.0], nut: [30.0, 18.0, 20.0], washer: [21.0, 37.0, 3.0], large: [22.0, 60.0, 4.0], holes: [17.5, 21.0, 22.0, 24.0] },
    Metric { name: "M24", d: 24.0, pitch: 3.0, shcs: [36.0, 24.0, 19.0, 12.0], button: [0.0; 4], csk: [0.0; 3], hex: [36.0, 15.0], set: [12.0, 10.0], nut: [36.0, 21.5, 24.0], washer: [25.0, 44.0, 4.0], large: [26.0, 72.0, 5.0], holes: [21.0, 25.0, 26.0, 28.0] },
];

/// Dowel pins (ISO 8734): diameter name and diameter.
const PINS: [(&str, f64); 12] = [("1.5", 1.5), ("2", 2.0), ("2.5", 2.5), ("3", 3.0), ("4", 4.0), ("5", 5.0), ("6", 6.0), ("8", 8.0), ("10", 10.0), ("12", 12.0), ("16", 16.0), ("20", 20.0)];

/// Deep groove ball bearings (ISO 15): designation, bore, outside, width.
#[rustfmt::skip]
const BEARINGS: [(&str, f64, f64, f64); 38] = [
    ("623", 3.0, 10.0, 4.0), ("624", 4.0, 13.0, 5.0), ("625", 5.0, 16.0, 5.0), ("626", 6.0, 19.0, 6.0), ("608", 8.0, 22.0, 7.0), ("627", 7.0, 22.0, 7.0), ("609", 9.0, 24.0, 7.0),
    ("6000", 10.0, 26.0, 8.0), ("6001", 12.0, 28.0, 8.0), ("6002", 15.0, 32.0, 9.0), ("6003", 17.0, 35.0, 10.0), ("6004", 20.0, 42.0, 12.0), ("6005", 25.0, 47.0, 12.0), ("6006", 30.0, 55.0, 13.0), ("6007", 35.0, 62.0, 14.0), ("6008", 40.0, 68.0, 15.0), ("6009", 45.0, 75.0, 16.0), ("6010", 50.0, 80.0, 16.0),
    ("6200", 10.0, 30.0, 9.0), ("6201", 12.0, 32.0, 10.0), ("6202", 15.0, 35.0, 11.0), ("6203", 17.0, 40.0, 12.0), ("6204", 20.0, 47.0, 14.0), ("6205", 25.0, 52.0, 15.0), ("6206", 30.0, 62.0, 16.0), ("6207", 35.0, 72.0, 17.0), ("6208", 40.0, 80.0, 18.0), ("6209", 45.0, 85.0, 19.0), ("6210", 50.0, 90.0, 20.0),
    ("6300", 10.0, 35.0, 11.0), ("6301", 12.0, 37.0, 12.0), ("6302", 15.0, 42.0, 13.0), ("6303", 17.0, 47.0, 14.0), ("6304", 20.0, 52.0, 15.0), ("6305", 25.0, 62.0, 17.0), ("6306", 30.0, 72.0, 19.0), ("6307", 35.0, 80.0, 21.0), ("6308", 40.0, 90.0, 23.0),
];

/// Preferred lengths of screws and pins (mm).
pub const LENGTHS: [f64; 37] = [2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 28.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0, 180.0, 200.0];

/// One piece of hardware: its kind, size, and length (screws and pins).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    pub kind: Kind,
    pub size: String,
    #[serde(default)]
    pub length: f64,
}

fn metric(size: &str) -> Option<&'static Metric> {
    METRIC.iter().find(|m| m.name.eq_ignore_ascii_case(size.trim()))
}

fn bearing(size: &str) -> Option<(&'static str, f64, f64, f64)> {
    BEARINGS.iter().copied().find(|b| b.0 == size.trim())
}

fn pin(size: &str) -> Option<f64> {
    let s = size.trim().trim_start_matches(['D', 'd', 'Ø']).trim();
    PINS.iter().find(|p| p.0 == s).map(|p| p.1)
}

impl Spec {
    pub fn new(kind: Kind, size: &str, length: f64) -> Spec {
        Spec { kind, size: size.trim().to_string(), length: if kind.has_length() { length } else { 0.0 } }
    }

    /// The usual piece of a kind: a middle size, a middle length.
    pub fn default_of(kind: Kind) -> Spec {
        let size = match kind {
            Kind::BallBearing => "608",
            Kind::DowelPin => "5",
            _ => "M5",
        };
        let size = if kind.sizes().contains(&size) { size } else { kind.sizes()[0] };
        let lengths = Spec::new(kind, size, 0.0).lengths();
        let length = lengths.iter().copied().find(|l| *l >= 16.0).or(lengths.last().copied()).unwrap_or(0.0);
        Spec::new(kind, size, length)
    }

    /// Nominal diameter: of the thread, the pin, or the bearing's bore.
    pub fn diameter(&self) -> f64 {
        match self.kind {
            Kind::DowelPin => pin(&self.size).unwrap_or(0.0),
            Kind::BallBearing => bearing(&self.size).map_or(0.0, |b| b.1),
            _ => metric(&self.size).map_or(0.0, |m| m.d),
        }
    }

    pub fn pitch(&self) -> Option<f64> {
        metric(&self.size).map(|m| m.pitch).filter(|_| !matches!(self.kind, Kind::DowelPin | Kind::BallBearing))
    }

    /// Lengths that are made in this size.
    pub fn lengths(&self) -> Vec<f64> {
        if !self.kind.has_length() {
            return vec![];
        }
        let d = self.diameter();
        let (lo, hi) = match self.kind {
            Kind::SocketHeadCapScrew => (d.max(3.0), (15.0 * d).min(200.0)),
            Kind::ButtonHeadScrew => ((1.3 * d).max(4.0), (10.0 * d).min(60.0)),
            Kind::CountersunkScrew => ((2.0 * d).max(6.0), (12.0 * d).min(120.0)),
            Kind::HexScrew => ((2.0 * d).max(6.0), (12.0 * d).min(200.0)),
            Kind::HexBolt => ((2.0 * d + 6.0) + d, (12.0 * d).min(200.0)),
            Kind::SetScrew => (d.max(2.0), (6.0 * d).min(60.0)),
            Kind::DowelPin => ((2.0 * d).max(4.0), (10.0 * d).min(100.0)),
            _ => (0.0, 0.0),
        };
        LENGTHS.iter().copied().filter(|l| *l >= lo - 1e-9 && *l <= hi + 1e-9).collect()
    }

    /// Everything about it is in the tables.
    pub fn valid(&self) -> Result<(), String> {
        if !self.kind.sizes().contains(&self.size.as_str()) {
            return Err(format!("{} {} is not made in size {}. Sizes: {}.", self.kind.label(), self.kind.standard(), self.size, self.kind.sizes().join(", ")));
        }
        if self.kind.has_length() && !self.lengths().iter().any(|l| (l - self.length).abs() < 1e-6) {
            let l: Vec<String> = self.lengths().iter().map(|l| fmt(*l)).collect();
            return Err(format!("{} {} is not made {} mm long. Lengths: {}.", self.kind.label(), self.size, fmt(self.length), l.join(", ")));
        }
        Ok(())
    }

    /// "Socket Head Cap Screw ISO 4762 M5 x 16".
    pub fn name(&self) -> String {
        let size = match self.kind {
            Kind::DowelPin => format!("{} x {}", fmt(self.diameter()), fmt(self.length)),
            _ if self.kind.has_length() => format!("{} x {}", self.size, fmt(self.length)),
            Kind::BallBearing => self.size.clone(),
            _ => self.size.clone(),
        };
        format!("{} {} {}", self.kind.label(), self.kind.standard(), size)
    }

    /// The round face a mate holds on to: radius, and the middle of the face
    /// along Z. The shank of a screw or pin, the hole of a nut or washer,
    /// the outside of a bearing (in a housing) or its bore (on a shaft).
    pub fn axis_face(&self, bore: bool) -> (f64, f64) {
        let d = self.diameter();
        match self.kind {
            Kind::SocketHeadCapScrew | Kind::ButtonHeadScrew | Kind::HexBolt | Kind::HexScrew | Kind::CountersunkScrew | Kind::SetScrew => (self.shank_radius(), -self.length / 2.0),
            Kind::DowelPin => (d / 2.0, -self.length / 2.0),
            Kind::HexNut | Kind::LockNut | Kind::Washer | Kind::LargeWasher => (self.hole() / 2.0, self.height() / 2.0),
            Kind::BallBearing => {
                let b = bearing(&self.size).unwrap_or(("", 0.0, 0.0, 0.0));
                (if bore { b.1 } else { b.2 } / 2.0, b.3 / 2.0)
            }
        }
    }

    /// The hole through a nut or washer.
    pub fn hole(&self) -> f64 {
        let m = metric(&self.size);
        match self.kind {
            Kind::Washer => m.map_or(0.0, |m| m.washer[0]),
            Kind::LargeWasher => m.map_or(0.0, |m| m.large[0]),
            _ => self.diameter(),
        }
    }

    /// How tall it stands on its seat: a nut, a washer, a bearing; the head
    /// of a screw.
    pub fn height(&self) -> f64 {
        let Some(m) = metric(&self.size) else {
            return bearing(&self.size).map_or(0.0, |b| b.3);
        };
        match self.kind {
            Kind::SocketHeadCapScrew => m.shcs[1],
            Kind::ButtonHeadScrew => m.button[1],
            Kind::HexBolt | Kind::HexScrew => m.hex[1],
            Kind::HexNut => m.nut[1],
            Kind::LockNut => m.nut[2],
            Kind::Washer => m.washer[2],
            Kind::LargeWasher => m.large[2],
            _ => 0.0,
        }
    }

    /// The largest diameter on the seat (head, nut across corners, washer).
    pub fn outside(&self) -> f64 {
        let Some(m) = metric(&self.size) else {
            return bearing(&self.size).map_or(self.diameter(), |b| b.2);
        };
        match self.kind {
            Kind::SocketHeadCapScrew => m.shcs[0],
            Kind::ButtonHeadScrew => m.button[0],
            Kind::CountersunkScrew => m.csk[0],
            Kind::HexBolt | Kind::HexScrew => m.hex[0] / (30f64.to_radians().cos()),
            Kind::HexNut | Kind::LockNut => m.nut[0] / (30f64.to_radians().cos()),
            Kind::Washer => m.washer[1],
            Kind::LargeWasher => m.large[1],
            _ => m.d,
        }
    }

    /// The part, built from features.
    pub fn document(&self) -> Result<Document, String> {
        self.valid()?;
        let mut b = Builder { doc: Document::new(&self.name()) };
        b.doc.material = Some("Alloy Steel".into());
        let d = self.diameter();
        let l = self.length;
        let chamfer = |d: f64| (0.08 * d).clamp(0.15, 1.5);
        match self.kind {
            Kind::SocketHeadCapScrew => {
                let m = metric(&self.size).unwrap();
                let [dk, k, s, t] = m.shcs;
                let e = (0.06 * dk).max(0.2);
                let thread = self.thread_from(l);
                let rt = self.thread_radius();
                let mut p = shank(l, d, rt, chamfer(d), thread);
                p.extend([(0.0, dk / 2.0), (k - e, dk / 2.0), (k, dk / 2.0 - e), (k, 0.0)]);
                b.revolve(&p, false);
                b.socket(k, s, t);
                b.look(black(), Some((-l + thread / 2.0, rt)), m.pitch);
            }
            Kind::ButtonHeadScrew => {
                let m = metric(&self.size).unwrap();
                let [dk, k, s, t] = m.button;
                let thread = self.thread_from(l);
                let rt = self.thread_radius();
                b.button(&shank(l, d, rt, chamfer(d), thread), dk, k);
                b.socket(k, s, t);
                b.look(black(), Some((-l + thread / 2.0, rt)), m.pitch);
            }
            Kind::CountersunkScrew => {
                let m = metric(&self.size).unwrap();
                let [dk, s, t] = m.csk;
                let k = (dk - d) / 2.0;
                let thread = self.thread_from(l - k);
                let rt = self.thread_radius();
                // The shank up to the cone under the head.
                let mut p = shank(l - k, d, rt, chamfer(d), thread);
                for q in &mut p {
                    q.0 -= k;
                }
                let neck = p.last().map_or(rt, |q| q.1);
                p.extend([(-k, neck), (0.0, dk / 2.0), (0.0, 0.0)]);
                b.revolve(&p, false);
                b.socket(0.0, s, t);
                b.look(black(), Some((-l + thread / 2.0, rt)), m.pitch);
            }
            Kind::HexBolt | Kind::HexScrew => {
                let m = metric(&self.size).unwrap();
                let [s, k] = m.hex;
                let thread = if self.kind == Kind::HexScrew { l } else { self.thread_from(l) };
                let rt = self.thread_radius();
                b.hexagon(s, None, 0.0, k);
                let mut p = shank(l, d, rt, chamfer(d), thread);
                p.push((0.0, 0.0));
                b.revolve(&p, false);
                b.hex_chamfer(s, k, true);
                b.look(zinc(), Some((-l + thread / 2.0, rt)), m.pitch);
            }
            Kind::SetScrew => {
                let m = metric(&self.size).unwrap();
                let [s, t] = m.set;
                let c = chamfer(d);
                let point = (0.25 * d).max(0.3);
                let rt = self.thread_radius();
                b.revolve(&[(-l, 0.0), (-l, rt - point), (-l + point, rt), (-c, rt), (0.0, rt - c), (0.0, 0.0)], false);
                b.socket(0.0, s, t);
                b.look(black(), Some((-l / 2.0, rt)), m.pitch);
            }
            Kind::HexNut | Kind::LockNut => {
                let m = metric(&self.size).unwrap();
                let s = m.nut[0];
                let h = if self.kind == Kind::LockNut { m.nut[1] * 0.85 } else { m.nut[1] };
                b.hexagon(s, Some(d), 0.0, h);
                b.hex_chamfer(s, h, true);
                b.hex_chamfer(s, 0.0, false);
                if self.kind == Kind::LockNut {
                    // The nylon ring on top, in its cap.
                    let top = m.nut[2];
                    let r = 0.46 * s;
                    let e = (top - h).min(0.15 * s);
                    b.revolve(&[(h, d / 2.0), (h, r), (top - e, r), (top, r - e), (top, d / 2.0)], false);
                    b.look(zinc(), Some((h / 2.0, d / 2.0)), m.pitch);
                    b.paint_face(FaceRef { point: DVec3::new(0.0, 0.0, top), normal: DVec3::Z, radius: 0.0 }, nylon());
                } else {
                    b.look(zinc(), Some((h / 2.0, d / 2.0)), m.pitch);
                }
            }
            Kind::Washer | Kind::LargeWasher => {
                let h = self.height();
                b.ring(self.outside(), self.hole(), h);
                b.look(zinc(), None, 1.0);
            }
            Kind::DowelPin => {
                let c = (0.12 * d).max(0.2);
                b.revolve(&[(-l, 0.0), (-l, d / 2.0 - c), (-l + c, d / 2.0), (-c, d / 2.0), (0.0, d / 2.0 - c), (0.0, 0.0)], false);
                b.look(polished(), None, 1.0);
            }
            Kind::BallBearing => {
                let (_, bore, od, w) = bearing(&self.size).unwrap();
                let rs = (0.05 * w).clamp(0.15, 1.1);
                let wall = (od - bore) * 0.18;
                let (ri, ro) = (bore / 2.0 + wall, od / 2.0 - wall);
                let e = (0.06 * w).clamp(0.2, 0.6);
                let (r1, r2) = (bore / 2.0, od / 2.0);
                b.revolve(
                    &[
                        (0.0, r1 + rs),
                        (rs, r1),
                        (w - rs, r1),
                        (w, r1 + rs),
                        (w, ri),
                        (w - e, ri),
                        (w - e, ro),
                        (w, ro),
                        (w, r2 - rs),
                        (w - rs, r2),
                        (rs, r2),
                        (0.0, r2 - rs),
                        (0.0, ro),
                        (e, ro),
                        (e, ri),
                        (0.0, ri),
                    ],
                    true,
                );
                b.look(chrome(), None, 1.0);
                let shield = Appearance { name: "bearing shield".into(), color: [0.32, 0.33, 0.35], metallic: 0.8, roughness: 0.35, transparency: 0.0, glow: 0.0, texture: None };
                b.paint_face(FaceRef { point: DVec3::new(0.0, 0.0, e), normal: -DVec3::Z, radius: 0.0 }, shield.clone());
                b.paint_face(FaceRef { point: DVec3::new(0.0, 0.0, w - e), normal: DVec3::Z, radius: 0.0 }, shield);
            }
        }
        Ok(b.doc)
    }

    /// The radius of the threaded part of a shank.
    fn thread_radius(&self) -> f64 {
        self.diameter() / 2.0 - 0.1 * self.pitch().unwrap_or(0.0)
    }

    /// The radius of the shank where a mate holds it: the plain part, or the
    /// thread when it runs to the head.
    fn shank_radius(&self) -> f64 {
        let plain = match self.kind {
            Kind::SocketHeadCapScrew | Kind::ButtonHeadScrew | Kind::HexBolt => self.thread_from(self.length) < self.length - 1e-9,
            Kind::CountersunkScrew => {
                let k = (self.outside() - self.diameter()) / 2.0;
                self.thread_from(self.length - k) < self.length - k - 1e-9
            }
            _ => false,
        };
        if plain || self.kind == Kind::DowelPin { self.diameter() / 2.0 } else { self.thread_radius() }
    }

    /// Where the thread starts on a shank of length `l`: all of it, or the
    /// ISO length b (2d + 12 for heads with a socket, 2d + 6 for hex bolts).
    fn thread_from(&self, l: f64) -> f64 {
        let d = self.diameter();
        let b = match self.kind {
            Kind::HexBolt => 2.0 * d + 6.0,
            _ => 2.0 * d + 12.0,
        };
        // Short ones are threaded to the head.
        if l <= b + 2.0 * d { l } else { b }
    }

    /// The size of a screw (or nut, washer) for a round hole of diameter
    /// `hole`: through which it passes, or which is drilled for its thread.
    /// The best size and how far off the hole is from what it should be.
    pub fn size_for_hole(kind: Kind, hole: f64) -> Option<(String, f64)> {
        match kind {
            Kind::DowelPin => PINS.iter().map(|p| (p.0.to_string(), (p.1 - hole).abs())).min_by(|a, b| a.1.total_cmp(&b.1)),
            Kind::BallBearing => BEARINGS.iter().map(|b| (b.0.to_string(), (b.2 - hole).abs())).min_by(|a, b| a.1.total_cmp(&b.1)),
            // Nominal, tapped and normal clearance first; close and loose
            // clearances count a little less.
            k => METRIC.iter().filter(|m| k.fits(m)).map(|m| (m.name.to_string(), [(m.d, 0.0), (m.holes[0], 0.0), (m.holes[1], 0.02), (m.holes[2], 0.0), (m.holes[3], 0.05)].iter().map(|(x, p)| (x - hole).abs() + p).fold(f64::MAX, f64::min))).min_by(|a, b| a.1.total_cmp(&b.1)),
        }
    }

    /// The bearing that fits on a shaft of this diameter (its bore).
    pub fn bearing_for_shaft(shaft: f64) -> Option<(String, f64)> {
        BEARINGS.iter().map(|b| (b.0.to_string(), (b.1 - shaft).abs())).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The standard length nearest to `want`: the next longer, or with
    /// `shorter` the next shorter one.
    pub fn length_for(&self, want: f64, shorter: bool) -> Option<f64> {
        let l = self.lengths();
        if shorter {
            l.iter().copied().filter(|x| *x <= want + 1e-6).last().or(l.first().copied())
        } else {
            l.iter().copied().find(|x| *x >= want - 1e-6).or(l.last().copied())
        }
    }
}

/// A shank from its tip at z = -l up to z = 0, as (z, r) points: chamfered
/// at the tip, the thread (`thread` long) a little thinner than the rest so
/// that it is a face of its own, for its cosmetic thread.
fn shank(l: f64, d: f64, rt: f64, c: f64, thread: f64) -> Vec<(f64, f64)> {
    let mut p = vec![(-l, 0.0), (-l, rt - c), (-l + c, rt), (-l + thread, rt)];
    if thread < l - 1e-9 {
        p.push((-l + thread, d / 2.0));
        p.push((0.0, d / 2.0));
    }
    p
}

fn fmt(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn black() -> Appearance {
    Appearance { name: "black oxide steel".into(), color: [0.07, 0.07, 0.08], metallic: 0.55, roughness: 0.42, transparency: 0.0, glow: 0.0, texture: None }
}

fn zinc() -> Appearance {
    Appearance { name: "zinc plated steel".into(), color: [0.78, 0.79, 0.81], metallic: 0.9, roughness: 0.32, transparency: 0.0, glow: 0.0, texture: None }
}

fn polished() -> Appearance {
    Appearance { name: "polished steel".into(), color: [0.8, 0.81, 0.82], metallic: 1.0, roughness: 0.12, transparency: 0.0, glow: 0.0, texture: None }
}

fn chrome() -> Appearance {
    Appearance { name: "bearing steel".into(), color: [0.83, 0.84, 0.86], metallic: 1.0, roughness: 0.14, transparency: 0.0, glow: 0.0, texture: None }
}

fn nylon() -> Appearance {
    Appearance { name: "nylon".into(), color: [0.93, 0.92, 0.88], metallic: 0.0, roughness: 0.5, transparency: 0.0, glow: 0.0, texture: None }
}

struct Builder {
    doc: Document,
}

/// The points of a profile without one repeated after itself.
fn distinct(p: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = vec![];
    for q in p {
        if out.last().is_none_or(|l| (l.0 - q.0).abs() + (l.1 - q.1).abs() > 1e-9) {
            out.push(*q);
        }
    }
    if out.len() > 2 && (out[0].0 - out[out.len() - 1].0).abs() + (out[0].1 - out[out.len() - 1].1).abs() < 1e-9 {
        out.pop();
    }
    out
}

impl Builder {
    fn sketch(&mut self, plane: PlaneRef, s: Sketch) -> FeatureId {
        self.doc.add_feature(FeatureKind::Sketch { plane, sketch: s })
    }

    /// Turned about Z, from a profile of (z, r) points, closed by itself.
    /// The sketch is on the Right plane, where sketch x is -Z and y is +Y.
    fn revolve(&mut self, profile: &[(f64, f64)], separate: bool) {
        let profile = distinct(profile);
        let mut s = Sketch::new();
        let pts: Vec<usize> = profile.iter().map(|(z, r)| s.add_point(DVec2::new(-z, *r))).collect();
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if a != b && s.p(a).distance(s.p(b)) > 1e-9 {
                s.add_line(a, b, false);
            }
        }
        let (a, b) = (s.add_point(DVec2::new(-1.0, 0.0)), s.add_point(DVec2::new(1.0, 0.0)));
        let axis = s.add_line(a, b, true);
        let id = self.sketch(PlaneRef::Std(StdPlane::Right), s);
        self.doc.add_feature(FeatureKind::Revolve { sketch: id, cut: false, angle_deg: 360.0, axis: Some(axis), reverse: false, mid_plane: false, edge_axis: None, more: RevolveMore::default() });
        let _ = separate;
    }

    /// A cut turned about Z from a closed (z, r) profile.
    fn revolve_cut(&mut self, profile: &[(f64, f64)]) {
        let profile = distinct(profile);
        let mut s = Sketch::new();
        let pts: Vec<usize> = profile.iter().map(|(z, r)| s.add_point(DVec2::new(-z, *r))).collect();
        for i in 0..pts.len() {
            s.add_line(pts[i], pts[(i + 1) % pts.len()], false);
        }
        let (a, b) = (s.add_point(DVec2::new(-1.0, 0.0)), s.add_point(DVec2::new(1.0, 0.0)));
        let axis = s.add_line(a, b, true);
        let id = self.sketch(PlaneRef::Std(StdPlane::Right), s);
        self.doc.add_feature(FeatureKind::Revolve { sketch: id, cut: true, angle_deg: 360.0, axis: Some(axis), reverse: false, mid_plane: false, edge_axis: None, more: RevolveMore::default() });
    }

    /// A button head screw: shank, and a domed head.
    fn button(&mut self, shank: &[(f64, f64)], dk: f64, k: f64) {
        let mut s = Sketch::new();
        let mut p = shank.to_vec();
        p.push((0.0, dk / 2.0));
        let pts: Vec<usize> = distinct(&p).iter().map(|(z, r)| s.add_point(DVec2::new(-z, *r))).collect();
        for w in pts.windows(2) {
            s.add_line(w[0], w[1], false);
        }
        // The dome: an arc from the rim to the top, its center on the axis.
        let r = dk / 2.0;
        let c_z = (k * k - r * r) / (2.0 * k);
        let top = s.add_point(DVec2::new(-k, 0.0));
        let center = s.add_point(DVec2::new(-c_z, 0.0));
        s.add_entity(EntityKind::Arc { center, start: *pts.last().unwrap(), end: top }, false);
        s.add_line(top, pts[0], false);
        let (a, b) = (s.add_point(DVec2::new(-1.0, 0.0)), s.add_point(DVec2::new(1.0, 0.0)));
        let axis = s.add_line(a, b, true);
        let id = self.sketch(PlaneRef::Std(StdPlane::Right), s);
        self.doc.add_feature(FeatureKind::Revolve { sketch: id, cut: false, angle_deg: 360.0, axis: Some(axis), reverse: false, mid_plane: false, edge_axis: None, more: RevolveMore::default() });
    }

    /// A hexagon `s` across flats, with a round hole, from z0 up by h.
    fn hexagon(&mut self, s: f64, hole: Option<f64>, z0: f64, h: f64) {
        let mut sk = Sketch::new();
        let r = s / (2.0 * 30f64.to_radians().cos());
        let pts: Vec<usize> = (0..6).map(|i| sk.add_point(DVec2::from_angle(i as f64 * std::f64::consts::FRAC_PI_3) * r)).collect();
        for i in 0..6 {
            sk.add_line(pts[i], pts[(i + 1) % 6], false);
        }
        if let Some(d) = hole {
            sk.add_entity(EntityKind::Circle { center: crate::sketch::ORIGIN, radius: d / 2.0 }, false);
        }
        let plane = self.plane_at(z0);
        let id = self.sketch(plane, sk);
        self.doc.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { end: EndCondition::Blind, depth: h, ..Default::default() } });
    }

    /// A ring from z = 0 up by h.
    fn ring(&mut self, outside: f64, hole: f64, h: f64) {
        let mut sk = Sketch::new();
        sk.add_entity(EntityKind::Circle { center: crate::sketch::ORIGIN, radius: outside / 2.0 }, false);
        sk.add_entity(EntityKind::Circle { center: crate::sketch::ORIGIN, radius: hole / 2.0 }, false);
        let id = self.sketch(PlaneRef::Std(StdPlane::Front), sk);
        self.doc.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { end: EndCondition::Blind, depth: h, ..Default::default() } });
    }

    /// The Front plane moved up to z, as a reference plane where needed.
    fn plane_at(&mut self, z: f64) -> PlaneRef {
        if z.abs() < 1e-9 {
            return PlaneRef::Std(StdPlane::Front);
        }
        let id = self.doc.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: z, flip: false });
        self.doc.shown.push((id, false));
        PlaneRef::Feature(id)
    }

    /// A hexagon socket `s` across flats, `t` deep, from the face at z down.
    fn socket(&mut self, z: f64, s: f64, t: f64) {
        let mut sk = Sketch::new();
        let r = s / (2.0 * 30f64.to_radians().cos());
        let pts: Vec<usize> = (0..6).map(|i| sk.add_point(DVec2::from_angle(i as f64 * std::f64::consts::FRAC_PI_3) * r)).collect();
        for i in 0..6 {
            sk.add_line(pts[i], pts[(i + 1) % 6], false);
        }
        let plane = self.plane_at(z);
        let id = self.sketch(plane, sk);
        // A cut goes against the normal: down into the head.
        self.doc.add_feature(FeatureKind::Extrude { sketch: id, cut: true, params: ExtrudeParams { end: EndCondition::Blind, depth: t, ..Default::default() } });
    }

    /// The 30° chamfer that turns the corners off a hexagon's face at z,
    /// the top one (`up`) or the bottom one.
    fn hex_chamfer(&mut self, s: f64, z: f64, up: bool) {
        let r0 = 0.47 * s;
        let out = s / (2.0 * 30f64.to_radians().cos()) + 0.5;
        let drop = (out - r0) * 30f64.to_radians().tan();
        let k = if up { -1.0 } else { 1.0 };
        self.revolve_cut(&[(z, r0), (z, out), (z + k * drop, out)]);
    }

    /// The part's look, and the cosmetic thread on the round face whose
    /// middle is at (z, r).
    fn look(&mut self, a: Appearance, thread: Option<(f64, f64)>, pitch: f64) {
        if let Some((z, r)) = thread {
            let mut t = a.clone();
            t.name = format!("{} thread", a.name);
            t.texture = Some(Texture { pattern: Pattern::Thread, size: pitch, angle: 0.0 });
            self.paint_face(FaceRef { point: DVec3::new(0.0, 0.0, z), normal: DVec3::ZERO, radius: r }, t);
        }
        self.doc.color = a.color;
        self.doc.look = Some(a);
    }

    fn paint_face(&mut self, f: FaceRef, look: Appearance) {
        self.doc.paints.push(Paint { on: Target::Face(f), look });
    }
}
