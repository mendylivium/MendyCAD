//! Hardware: standard screws, bolts, nuts, washers, pins and bearings, ISO,
//! ANSI (inch and metric), AS, BSI, DIN, GB, IS, JIS and KS, as SolidWorks'
//! Toolbox has them. Each is made as a part with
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

/// The standard a piece is made to. ANSI (inch) is the only inch one; the
/// others are metric, in the ISO sizes, each with its own numbers (and DIN,
/// JIS and KS with their own hexagons).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Standard {
    #[default]
    Iso,
    Ansi,
    AnsiMetric,
    As,
    Bsi,
    Din,
    Gb,
    Is,
    Jis,
    Ks,
}

impl Standard {
    /// In the order of the list in the pane.
    pub const ALL: [Standard; 10] = [Standard::Ansi, Standard::AnsiMetric, Standard::As, Standard::Bsi, Standard::Din, Standard::Gb, Standard::Is, Standard::Iso, Standard::Jis, Standard::Ks];

    pub fn label(self) -> &'static str {
        match self {
            Standard::Iso => "ISO",
            Standard::Ansi => "ANSI Inch",
            Standard::AnsiMetric => "ANSI Metric",
            Standard::As => "AS",
            Standard::Bsi => "BSI",
            Standard::Din => "DIN",
            Standard::Gb => "GB",
            Standard::Is => "IS",
            Standard::Jis => "JIS",
            Standard::Ks => "KS",
        }
    }

    /// Where it comes from, for a tooltip.
    pub fn about(self) -> &'static str {
        match self {
            Standard::Iso => "International (metric)",
            Standard::Ansi => "American, inch sizes (ASME)",
            Standard::AnsiMetric => "American, metric sizes (ASME ...M)",
            Standard::As => "Australian (metric)",
            Standard::Bsi => "British (metric)",
            Standard::Din => "German (metric)",
            Standard::Gb => "Chinese (metric)",
            Standard::Is => "Indian (metric)",
            Standard::Jis => "Japanese (metric)",
            Standard::Ks => "Korean (metric)",
        }
    }

    /// Inch sizes.
    pub fn inch(self) -> bool {
        self == Standard::Ansi
    }

    /// "iso", "metric", "ansi", "inch", "din", "jis", "ansi metric"...
    pub fn parse(text: &str) -> Option<Standard> {
        let t = text.trim().to_lowercase().replace(['_', '-'], " ");
        match t.as_str() {
            "iso" | "metric" | "mm" => Some(Standard::Iso),
            "ansi" | "asme" | "inch" | "in" | "imperial" | "unc" | "ansi inch" => Some(Standard::Ansi),
            "ansi metric" | "asme metric" | "ansimetric" => Some(Standard::AnsiMetric),
            "as" | "australian" => Some(Standard::As),
            "bsi" | "bs" | "british" => Some(Standard::Bsi),
            "din" | "german" => Some(Standard::Din),
            "gb" | "gb/t" | "chinese" => Some(Standard::Gb),
            "is" | "indian" => Some(Standard::Is),
            "jis" | "japanese" => Some(Standard::Jis),
            "ks" | "korean" => Some(Standard::Ks),
            _ => None,
        }
    }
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

    /// The standard of the metric kind.
    pub fn standard(self) -> &'static str {
        self.standard_in(Standard::Iso)
    }

    /// Its number in a standard; ISO's where that standard has none.
    pub fn standard_in(self, st: Standard) -> &'static str {
        self.number_in(st).unwrap_or_else(|| self.iso_number())
    }

    /// Made to this standard: it has a number in it.
    pub fn made_in(self, st: Standard) -> bool {
        self.number_in(st).is_some()
    }

    /// Its number in a standard, if that standard has the kind.
    pub fn number_in(self, st: Standard) -> Option<&'static str> {
        use Kind::*;
        let n = match st {
            Standard::Iso => self.iso_number(),
            Standard::Ansi => match self {
                Kind::SocketHeadCapScrew | Kind::ButtonHeadScrew | Kind::CountersunkScrew | Kind::SetScrew => "ASME B18.3",
                Kind::HexBolt | Kind::HexScrew => "ASME B18.2.1",
                Kind::HexNut => "ASME B18.2.2",
                Kind::LockNut => "ASME B18.16.6",
                Kind::Washer => "ASME B18.22.1 Narrow",
                Kind::LargeWasher => "ASME B18.22.1 Wide",
                Kind::DowelPin => "ASME B18.8.2",
                Kind::BallBearing => "ABMA 12 (inch)",
            },
            Standard::AnsiMetric => match self {
                SocketHeadCapScrew => "ASME B18.3.1M",
                ButtonHeadScrew => "ASME B18.3.4M",
                CountersunkScrew => "ASME B18.3.5M",
                HexBolt => "ASME B18.2.3.5M",
                HexScrew => "ASME B18.2.3.1M",
                SetScrew => "ASME B18.3.6M",
                HexNut => "ASME B18.2.4.1M",
                LockNut => "ASME B18.16.3M",
                Washer => "ASME B18.22M",
                LargeWasher => return None,
                DowelPin => "ASME B18.8.5M",
                BallBearing => "ABMA 20",
            },
            Standard::As => match self {
                SocketHeadCapScrew => "AS 1420",
                HexBolt => "AS 1111.1",
                HexScrew => "AS 1111.2",
                HexNut => "AS 1112.1",
                Washer => "AS 1237.1",
                _ => return None,
            },
            Standard::Bsi => match self {
                SocketHeadCapScrew => "BS EN ISO 4762",
                ButtonHeadScrew => "BS EN ISO 7380-1",
                CountersunkScrew => "BS EN ISO 10642",
                HexBolt => "BS EN ISO 4014",
                HexScrew => "BS EN ISO 4017",
                SetScrew => "BS EN ISO 4026",
                HexNut => "BS EN ISO 4032",
                LockNut => "BS EN ISO 10511",
                Washer => "BS EN ISO 7089",
                LargeWasher => "BS EN ISO 7093-1",
                DowelPin => "BS EN ISO 8734",
                BallBearing => "BS ISO 15",
            },
            Standard::Din => match self {
                SocketHeadCapScrew => "DIN 912",
                ButtonHeadScrew => return None,
                CountersunkScrew => "DIN 7991",
                HexBolt => "DIN 931",
                HexScrew => "DIN 933",
                SetScrew => "DIN 913",
                HexNut => "DIN 934",
                LockNut => "DIN 985",
                Washer => "DIN 125-A",
                LargeWasher => "DIN 9021",
                DowelPin => "DIN 6325",
                BallBearing => "DIN 625",
            },
            Standard::Gb => match self {
                SocketHeadCapScrew => "GB/T 70.1",
                ButtonHeadScrew => "GB/T 70.2",
                CountersunkScrew => "GB/T 70.3",
                HexBolt => "GB/T 5782",
                HexScrew => "GB/T 5783",
                SetScrew => "GB/T 77",
                HexNut => "GB/T 6170",
                LockNut => "GB/T 889.1",
                Washer => "GB/T 97.1",
                LargeWasher => "GB/T 96.1",
                DowelPin => "GB/T 119.2",
                BallBearing => "GB/T 276",
            },
            Standard::Is => match self {
                SocketHeadCapScrew => "IS 2269",
                HexBolt => "IS 1364-1",
                HexScrew => "IS 1364-2",
                HexNut => "IS 1364-3",
                Washer => "IS 2016",
                _ => return None,
            },
            Standard::Jis => match self {
                SocketHeadCapScrew => "JIS B 1176",
                ButtonHeadScrew => "JIS B 1174",
                CountersunkScrew => "JIS B 1194",
                HexBolt | HexScrew => "JIS B 1180",
                SetScrew => "JIS B 1177",
                HexNut => "JIS B 1181",
                LockNut => return None,
                Washer | LargeWasher => "JIS B 1256",
                DowelPin => "JIS B 1354",
                BallBearing => "JIS B 1521",
            },
            Standard::Ks => match self {
                SocketHeadCapScrew => "KS B 1003",
                HexBolt | HexScrew => "KS B 1002",
                HexNut => "KS B 1012",
                Washer => "KS B 1326",
                BallBearing => "KS B 2023",
                _ => return None,
            },
        };
        Some(n)
    }

    fn iso_number(self) -> &'static str {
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
        let exact = Kind::ALL.iter().copied().find(|k| k.label().to_lowercase() == t || Standard::ALL.iter().any(|s| k.number_in(*s).is_some_and(|n| n.to_lowercase() == t)) || format!("{k:?}").to_lowercase() == t.replace(' ', ""));
        // Inch names: flat head socket cap screw, hex cap screw, fender washer.
        let exact = exact.or(match t {
            "flat head socket cap screw" | "flat head screw" | "flat head" => Some(Kind::CountersunkScrew),
            "hex cap screw" => Some(Kind::HexScrew),
            "button head socket cap screw" => Some(Kind::ButtonHeadScrew),
            "fender washer" | "wide washer" => Some(Kind::LargeWasher),
            "nylock nut" | "nylon insert lock nut" => Some(Kind::LockNut),
            _ => None,
        });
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

    /// Sizes of both standards, from small to large: metric, then inch.
    pub fn sizes(self) -> Vec<&'static str> {
        let mut v = self.sizes_in(Standard::Iso);
        v.extend(self.sizes_in(Standard::Ansi));
        v
    }

    /// Sizes of one standard.
    pub fn sizes_in(self, st: Standard) -> Vec<&'static str> {
        let inch = st.inch();
        match self {
            Kind::DowelPin => pins(inch).map(|p| p.0).collect(),
            Kind::BallBearing => bearings(inch).map(|b| b.0).collect(),
            k => threads(inch).filter(|m| k.fits(m)).map(|m| m.name).collect(),
        }
    }

    /// Made in this thread size: the table has its sizes.
    fn fits(self, m: &Metric) -> bool {
        match self {
            Kind::SocketHeadCapScrew => m.shcs[0] > 0.0,
            Kind::ButtonHeadScrew => m.button[0] > 0.0,
            Kind::CountersunkScrew => m.csk[0] > 0.0,
            Kind::HexBolt | Kind::HexScrew => m.hex[0] > 0.0,
            Kind::SetScrew => m.set[0] > 0.0,
            Kind::HexNut => m.nut[0] > 0.0,
            Kind::LockNut => m.nut[2] > 0.0,
            Kind::Washer => m.washer[0] > 0.0,
            Kind::LargeWasher => m.large[0] > 0.0,
            Kind::DowelPin | Kind::BallBearing => false,
        }
    }
}

/// A thread size and the sizes of the things made for it (mm; the inch
/// table is written in inches and read in mm).
#[derive(Clone, Copy)]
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
    Metric { name: "M2", d: 2.0, pitch: 0.4, shcs: [3.8, 2.0, 1.5, 1.0], button: [0.0; 4], csk: [0.0; 3], hex: [0.0; 2], set: [0.0; 2], nut: [4.0, 1.6, 0.0], washer: [2.2, 5.0, 0.3], large: [0.0; 3], holes: [1.6, 2.2, 2.4, 2.6] },
    Metric { name: "M2.5", d: 2.5, pitch: 0.45, shcs: [4.5, 2.5, 2.0, 1.1], button: [0.0; 4], csk: [0.0; 3], hex: [0.0; 2], set: [0.0; 2], nut: [5.0, 2.0, 0.0], washer: [2.7, 6.0, 0.5], large: [0.0; 3], holes: [2.05, 2.7, 2.9, 3.1] },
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

/// Unified inch threads (UNC) and what is made for them, in inches:
/// socket head cap screws, button heads and flat heads (82°, as made) and
/// set screws of ASME B18.3, hex cap screws of B18.2.1, nuts of B18.2.2 and
/// B18.16.6 (nylon insert), plain washers of B18.22.1 type A narrow and
/// wide; tap drills and close, normal and loose clearance drills.
#[rustfmt::skip]
const INCH: [Metric; 14] = [
    Metric { name: "#2-56", d: 0.086, pitch: 1.0 / 56.0, shcs: [0.140, 0.086, 0.078, 0.038], button: [0.0; 4], csk: [0.0; 3], hex: [0.0; 2], set: [0.035, 0.035], nut: [0.1875, 0.0625, 0.0], washer: [0.094, 0.250, 0.020], large: [0.0; 3], holes: [0.070, 0.089, 0.096, 0.104] },
    Metric { name: "#4-40", d: 0.112, pitch: 1.0 / 40.0, shcs: [0.183, 0.112, 0.094, 0.051], button: [0.213, 0.059, 0.078, 0.035], csk: [0.245, 0.0625, 0.040], hex: [0.0; 2], set: [0.050, 0.045], nut: [0.25, 0.094, 0.141], washer: [0.125, 0.312, 0.032], large: [0.0; 3], holes: [0.089, 0.116, 0.1285, 0.1406] },
    Metric { name: "#6-32", d: 0.138, pitch: 1.0 / 32.0, shcs: [0.226, 0.138, 0.109, 0.064], button: [0.262, 0.079, 0.094, 0.044], csk: [0.295, 0.078, 0.050], hex: [0.0; 2], set: [0.0625, 0.055], nut: [0.3125, 0.109, 0.172], washer: [0.156, 0.375, 0.049], large: [0.0; 3], holes: [0.1065, 0.144, 0.1495, 0.1695] },
    Metric { name: "#8-32", d: 0.164, pitch: 1.0 / 32.0, shcs: [0.270, 0.164, 0.141, 0.077], button: [0.312, 0.087, 0.125, 0.052], csk: [0.345, 0.094, 0.058], hex: [0.0; 2], set: [0.078, 0.065], nut: [0.344, 0.125, 0.203], washer: [0.188, 0.438, 0.049], large: [0.0; 3], holes: [0.136, 0.1695, 0.177, 0.1935] },
    Metric { name: "#10-24", d: 0.190, pitch: 1.0 / 24.0, shcs: [0.312, 0.190, 0.156, 0.090], button: [0.361, 0.096, 0.125, 0.057], csk: [0.395, 0.125, 0.066], hex: [0.0; 2], set: [0.094, 0.075], nut: [0.375, 0.125, 0.234], washer: [0.219, 0.500, 0.049], large: [0.0; 3], holes: [0.1495, 0.196, 0.201, 0.228] },
    Metric { name: "1/4-20", d: 0.250, pitch: 1.0 / 20.0, shcs: [0.375, 0.250, 0.188, 0.120], button: [0.437, 0.132, 0.156, 0.077], csk: [0.510, 0.156, 0.083], hex: [0.4375, 0.163], set: [0.125, 0.100], nut: [0.4375, 0.219, 0.328], washer: [0.281, 0.625, 0.065], large: [0.312, 0.734, 0.065], holes: [0.201, 0.257, 0.266, 0.281] },
    Metric { name: "5/16-18", d: 0.3125, pitch: 1.0 / 18.0, shcs: [0.469, 0.3125, 0.250, 0.151], button: [0.547, 0.166, 0.188, 0.098], csk: [0.630, 0.188, 0.100], hex: [0.500, 0.211], set: [0.156, 0.125], nut: [0.500, 0.266, 0.359], washer: [0.344, 0.688, 0.065], large: [0.375, 0.875, 0.083], holes: [0.257, 0.323, 0.332, 0.3438] },
    Metric { name: "3/8-16", d: 0.375, pitch: 1.0 / 16.0, shcs: [0.5625, 0.375, 0.3125, 0.182], button: [0.656, 0.199, 0.219, 0.120], csk: [0.750, 0.219, 0.117], hex: [0.5625, 0.243], set: [0.188, 0.150], nut: [0.5625, 0.328, 0.453], washer: [0.406, 0.812, 0.065], large: [0.438, 1.000, 0.083], holes: [0.3125, 0.386, 0.397, 0.4062] },
    Metric { name: "7/16-14", d: 0.4375, pitch: 1.0 / 14.0, shcs: [0.656, 0.4375, 0.375, 0.213], button: [0.0; 4], csk: [0.0; 3], hex: [0.625, 0.291], set: [0.219, 0.175], nut: [0.6875, 0.375, 0.484], washer: [0.469, 0.922, 0.065], large: [0.500, 1.250, 0.083], holes: [0.368, 0.4531, 0.4687, 0.4844] },
    Metric { name: "1/2-13", d: 0.500, pitch: 1.0 / 13.0, shcs: [0.750, 0.500, 0.375, 0.245], button: [0.875, 0.265, 0.3125, 0.158], csk: [0.990, 0.3125, 0.168], hex: [0.750, 0.323], set: [0.250, 0.200], nut: [0.750, 0.4375, 0.593], washer: [0.531, 1.062, 0.095], large: [0.562, 1.375, 0.109], holes: [0.4219, 0.5156, 0.5312, 0.5625] },
    Metric { name: "5/8-11", d: 0.625, pitch: 1.0 / 11.0, shcs: [0.9375, 0.625, 0.500, 0.307], button: [1.000, 0.331, 0.375, 0.190], csk: [1.230, 0.375, 0.202], hex: [0.9375, 0.403], set: [0.3125, 0.250], nut: [0.9375, 0.547, 0.718], washer: [0.656, 1.312, 0.095], large: [0.688, 1.750, 0.134], holes: [0.5312, 0.6406, 0.6562, 0.6875] },
    Metric { name: "3/4-10", d: 0.750, pitch: 1.0 / 10.0, shcs: [1.125, 0.750, 0.625, 0.370], button: [0.0; 4], csk: [1.470, 0.500, 0.218], hex: [1.125, 0.483], set: [0.375, 0.300], nut: [1.125, 0.641, 0.813], washer: [0.812, 1.469, 0.134], large: [0.812, 2.000, 0.148], holes: [0.6562, 0.7656, 0.7812, 0.8125] },
    Metric { name: "7/8-9", d: 0.875, pitch: 1.0 / 9.0, shcs: [1.3125, 0.875, 0.750, 0.432], button: [0.0; 4], csk: [0.0; 3], hex: [1.3125, 0.563], set: [0.0; 2], nut: [1.3125, 0.750, 0.937], washer: [0.938, 1.750, 0.134], large: [0.938, 2.250, 0.165], holes: [0.7656, 0.8906, 0.9062, 0.9375] },
    Metric { name: "1-8", d: 1.000, pitch: 1.0 / 8.0, shcs: [1.500, 1.000, 0.750, 0.495], button: [0.0; 4], csk: [0.0; 3], hex: [1.500, 0.627], set: [0.0; 2], nut: [1.500, 0.859, 1.000], washer: [1.062, 2.000, 0.134], large: [1.062, 2.500, 0.165], holes: [0.875, 1.0156, 1.0312, 1.0625] },
];

const MM: f64 = 25.4;

impl Metric {
    /// The same, from inches into millimetres.
    fn in_mm(&self) -> Metric {
        let s = |v: &[f64]| v.iter().map(|x| x * MM).collect::<Vec<f64>>();
        let a4 = |v: [f64; 4]| <[f64; 4]>::try_from(s(&v)).unwrap();
        let a3 = |v: [f64; 3]| <[f64; 3]>::try_from(s(&v)).unwrap();
        let a2 = |v: [f64; 2]| <[f64; 2]>::try_from(s(&v)).unwrap();
        Metric { name: self.name, d: self.d * MM, pitch: self.pitch * MM, shcs: a4(self.shcs), button: a4(self.button), csk: a3(self.csk), hex: a2(self.hex), set: a2(self.set), nut: a3(self.nut), washer: a3(self.washer), large: a3(self.large), holes: a4(self.holes) }
    }
}

/// The thread sizes of a standard, in mm.
fn threads(inch: bool) -> Box<dyn Iterator<Item = Metric>> {
    if inch { Box::new(INCH.iter().map(|m| m.in_mm())) } else { Box::new(METRIC.iter().copied()) }
}

fn pins(inch: bool) -> Box<dyn Iterator<Item = (&'static str, f64)>> {
    if inch { Box::new(PINS_INCH.iter().map(|p| (p.0, p.1 * MM))) } else { Box::new(PINS.iter().copied()) }
}

fn bearings(inch: bool) -> Box<dyn Iterator<Item = (&'static str, f64, f64, f64)>> {
    if inch { Box::new(BEARINGS_INCH.iter().map(|b| (b.0, b.1 * MM, b.2 * MM, b.3 * MM))) } else { Box::new(BEARINGS.iter().copied()) }
}

/// Dowel pins (ASME B18.8.2, hardened and ground), in inches.
const PINS_INCH: [(&str, f64); 13] = [("1/16", 0.0625), ("3/32", 0.09375), ("1/8", 0.125), ("5/32", 0.15625), ("3/16", 0.1875), ("1/4", 0.25), ("5/16", 0.3125), ("3/8", 0.375), ("7/16", 0.4375), ("1/2", 0.5), ("5/8", 0.625), ("3/4", 0.75), ("1", 1.0)];

/// Inch ball bearings (R series): designation, bore, outside, width, in
/// inches.
#[rustfmt::skip]
const BEARINGS_INCH: [(&str, f64, f64, f64); 9] = [
    ("R2", 0.125, 0.375, 0.156), ("R3", 0.1875, 0.5, 0.196), ("R4", 0.25, 0.625, 0.196), ("R6", 0.375, 0.875, 0.281), ("R8", 0.5, 1.125, 0.3125),
    ("R10", 0.625, 1.375, 0.344), ("R12", 0.75, 1.625, 0.4375), ("R14", 0.875, 1.875, 0.5), ("R16", 1.0, 2.0, 0.5),
];

/// Lengths of inch screws and pins, in inches.
const LENGTHS_INCH: [f64; 30] = [0.125, 0.1875, 0.25, 0.3125, 0.375, 0.4375, 0.5, 0.625, 0.75, 0.875, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0, 3.25, 3.5, 3.75, 4.0, 4.5, 5.0, 5.5, 6.0, 7.0, 8.0, 10.0];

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
    /// A metric standard other than ISO it is made to (DIN 912...). None:
    /// ISO, or ANSI for inch sizes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<Standard>,
}

/// A thread size of either standard, in mm.
fn metric(size: &str) -> Option<Metric> {
    let s = size.trim();
    METRIC.iter().copied().find(|m| m.name.eq_ignore_ascii_case(s)).or_else(|| INCH.iter().find(|m| m.name.eq_ignore_ascii_case(s)).map(|m| m.in_mm()))
}

fn bearing(size: &str) -> Option<(&'static str, f64, f64, f64)> {
    let s = size.trim();
    bearings(false).chain(bearings(true)).find(|b| b.0.eq_ignore_ascii_case(s))
}

fn pin(size: &str) -> Option<f64> {
    let s = size.trim().trim_start_matches(['D', 'd', 'Ø']).trim();
    pins(false).chain(pins(true)).find(|p| p.0 == s).map(|p| p.1)
}

/// Is this size an inch one?
fn is_inch(size: &str) -> bool {
    let s = size.trim();
    INCH.iter().any(|m| m.name.eq_ignore_ascii_case(s)) || PINS_INCH.iter().any(|p| p.0 == s) || BEARINGS_INCH.iter().any(|b| b.0.eq_ignore_ascii_case(s))
}

/// Inches, as a mixed fraction: "1-1/4", "3/8", "2".
pub fn inch_text(mm: f64) -> String {
    let x = mm / MM;
    let mut n = (x * 64.0).round() as i64;
    let whole = n / 64;
    n -= whole * 64;
    let mut den = 64;
    while n > 0 && n % 2 == 0 {
        n /= 2;
        den /= 2;
    }
    match (whole, n) {
        (w, 0) => format!("{w}"),
        (0, n) => format!("{n}/{den}"),
        (w, n) => format!("{w}-{n}/{den}"),
    }
}

impl Spec {
    pub fn new(kind: Kind, size: &str, length: f64) -> Spec {
        Spec { kind, size: size.trim().to_string(), length: if kind.has_length() { length } else { 0.0 }, standard: None }
    }

    /// The same, made to this standard (only a metric one other than ISO
    /// is kept: inch sizes are ANSI by themselves).
    pub fn in_std(mut self, st: Standard) -> Spec {
        self.standard = (!matches!(st, Standard::Iso | Standard::Ansi) && !is_inch(&self.size)).then_some(st);
        self
    }

    /// The same, of the standard asked for, if any.
    pub fn in_std_opt(self, st: Option<Standard>) -> Spec {
        match st {
            Some(st) => self.in_std(st),
            None => self,
        }
    }

    /// The usual metric piece of a kind: a middle size, a middle length.
    pub fn default_of(kind: Kind) -> Spec {
        Spec::default_in(kind, Standard::Iso)
    }

    pub fn default_in(kind: Kind, st: Standard) -> Spec {
        let size = match (kind, st.inch()) {
            (Kind::BallBearing, false) => "608",
            (Kind::DowelPin, false) => "5",
            (_, false) => "M5",
            (Kind::BallBearing, true) => "R8",
            (Kind::DowelPin, true) => "1/4",
            (_, true) => "1/4-20",
        };
        let sizes = kind.sizes_in(st);
        let size = if sizes.contains(&size) { size } else { sizes[0] };
        let lengths = Spec::new(kind, size, 0.0).lengths();
        let length = lengths.iter().copied().find(|l| *l >= 16.0).or(lengths.last().copied()).unwrap_or(0.0);
        Spec::new(kind, size, length).in_std(st)
    }

    /// The standard it is made to: ANSI by an inch size, else the metric
    /// one it was made to (ISO when none).
    pub fn standard(&self) -> Standard {
        if is_inch(&self.size) { Standard::Ansi } else { self.standard.unwrap_or(Standard::Iso) }
    }

    /// Its thread size, with what its standard makes differently: the
    /// hexagons of DIN, JIS and KS (M10 17, M12 19 across flats, where ISO
    /// has 16 and 18), the heads of DIN 931/933 and the nuts of DIN 934.
    fn m(&self) -> Option<Metric> {
        let mut m = metric(&self.size)?;
        let st = self.standard();
        if matches!(st, Standard::Din | Standard::Jis | Standard::Ks) {
            let s = match m.name {
                "M10" => 17.0,
                "M12" => 19.0,
                _ => 0.0,
            };
            if s > 0.0 {
                m.hex[0] = s;
                m.nut[0] = s;
            }
        }
        if st == Standard::Din {
            let k = match m.name {
                "M8" => 5.5,
                "M10" => 7.0,
                "M12" => 8.0,
                "M20" => 13.0,
                _ => m.hex[1],
            };
            if m.hex[0] > 0.0 {
                m.hex[1] = k;
            }
            let h = match m.name {
                "M2" => 1.6,
                "M2.5" => 2.0,
                "M3" => 2.4,
                "M4" => 3.2,
                "M5" => 4.0,
                "M6" => 5.0,
                "M8" => 6.5,
                "M10" => 8.0,
                "M12" => 10.0,
                "M16" => 13.0,
                "M20" => 16.0,
                "M24" => 19.0,
                _ => m.nut[1],
            };
            m.nut[1] = h;
        }
        Some(m)
    }

    /// A length as its standard writes it: "16 mm", "1-1/4 in".
    pub fn length_text(&self, l: f64) -> String {
        if self.standard().inch() { format!("{} in", inch_text(l)) } else { format!("{} mm", fmt(l)) }
    }

    /// Nominal diameter: of the thread, the pin, or the bearing's bore.
    pub fn diameter(&self) -> f64 {
        match self.kind {
            Kind::DowelPin => pin(&self.size).unwrap_or(0.0),
            Kind::BallBearing => bearing(&self.size).map_or(0.0, |b| b.1),
            _ => self.m().map_or(0.0, |m| m.d),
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
        let all: Vec<f64> = if self.standard().inch() { LENGTHS_INCH.iter().map(|l| l * MM).collect() } else { LENGTHS.to_vec() };
        all.into_iter().filter(|l| *l >= lo - 1e-9 && *l <= hi + 1e-9).collect()
    }

    /// Everything about it is in the tables.
    pub fn valid(&self) -> Result<(), String> {
        if !self.kind.sizes().contains(&self.size.as_str()) {
            return Err(format!("{} is not made in size {}. Sizes: {}.", self.kind.label(), self.size, self.kind.sizes().join(", ")));
        }
        if self.kind.has_length() && !self.lengths().iter().any(|l| (l - self.length).abs() < 1e-6) {
            let l: Vec<String> = self.lengths().iter().map(|l| self.length_text(*l)).collect();
            return Err(format!("{} {} is not made {} long ({} mm). Lengths: {}.", self.kind.label(), self.size, self.length_text(self.length), fmt(self.length), l.join(", ")));
        }
        Ok(())
    }

    /// "Socket Head Cap Screw ISO 4762 M5 x 16", "... ASME B18.3 1/4-20 x 1".
    pub fn name(&self) -> String {
        let st = self.standard();
        let long = |l: f64| if st.inch() { inch_text(l) } else { fmt(l) };
        let size = match self.kind {
            Kind::DowelPin if !st.inch() => format!("{} x {}", fmt(self.diameter()), fmt(self.length)),
            _ if self.kind.has_length() => format!("{} x {}", self.size, long(self.length)),
            _ => self.size.clone(),
        };
        format!("{} {} {}", self.kind.label(), self.kind.standard_in(st), size)
    }

    /// Half the angle of a countersunk head: 45° (ISO, 90°) or 41° (inch,
    /// 82°).
    fn csk_half(&self) -> f64 {
        if self.standard().inch() { 41f64.to_radians() } else { 45f64.to_radians() }
    }

    /// The height of a countersunk head.
    fn csk_height(&self) -> f64 {
        (self.outside() - self.diameter()) / 2.0 / self.csk_half().tan()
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
        let m = self.m();
        match self.kind {
            Kind::Washer => m.map_or(0.0, |m| m.washer[0]),
            Kind::LargeWasher => m.map_or(0.0, |m| m.large[0]),
            _ => self.diameter(),
        }
    }

    /// How tall it stands on its seat: a nut, a washer, a bearing; the head
    /// of a screw.
    pub fn height(&self) -> f64 {
        let Some(m) = self.m() else {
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
        let Some(m) = self.m() else {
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
                let m = self.m().unwrap();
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
                let m = self.m().unwrap();
                let [dk, k, s, t] = m.button;
                let thread = self.thread_from(l);
                let rt = self.thread_radius();
                b.button(&shank(l, d, rt, chamfer(d), thread), dk, k);
                b.socket(k, s, t);
                b.look(black(), Some((-l + thread / 2.0, rt)), m.pitch);
            }
            Kind::CountersunkScrew => {
                let m = self.m().unwrap();
                let [dk, s, t] = m.csk;
                let k = self.csk_height();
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
                let m = self.m().unwrap();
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
                let m = self.m().unwrap();
                let [s, t] = m.set;
                let c = chamfer(d);
                let point = (0.25 * d).max(0.3);
                let rt = self.thread_radius();
                b.revolve(&[(-l, 0.0), (-l, rt - point), (-l + point, rt), (-c, rt), (0.0, rt - c), (0.0, 0.0)], false);
                b.socket(0.0, s, t);
                b.look(black(), Some((-l / 2.0, rt)), m.pitch);
            }
            Kind::HexNut | Kind::LockNut => {
                let m = self.m().unwrap();
                let s = m.nut[0];
                let h = if self.kind == Kind::LockNut { m.nut[1] * 0.85 } else { m.nut[1] };
                b.hexagon(s, Some(d), 0.0, h);
                b.hex_chamfer(s, h, true);
                b.hex_chamfer(s, 0.0, false);
                if self.kind == Kind::LockNut {
                    // The nylon ring on top, in its cap.
                    let top = m.nut[2];
                    let r = 0.46 * s;
                    // No deeper than the cap is thick: it would cut back
                    // across the hole (M10 did).
                    let e = (top - h).min(0.15 * s).min((r - d / 2.0) * 0.8);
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
                let k = self.csk_height();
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
        Spec::size_for_hole_in(kind, hole, None)
    }

    /// The same, of one standard only, or of either.
    pub fn size_for_hole_in(kind: Kind, hole: f64, st: Option<Standard>) -> Option<(String, f64)> {
        Spec::size_for(kind, hole, st, None)
    }

    /// The same, knowing whether the hole is blind (so tapped: a tap drill
    /// is likelier than a clearance) or goes through.
    pub fn size_for(kind: Kind, hole: f64, st: Option<Standard>, blind: Option<bool>) -> Option<(String, f64)> {
        let (tap, clear) = match blind {
            Some(true) => (0.0, 0.03),
            Some(false) => (0.03, 0.0),
            None => (0.0, 0.0),
        };
        let inch: Vec<bool> = match st {
            Some(s) => vec![s.inch()],
            None => vec![false, true],
        };
        let best = |v: Vec<(String, f64)>| v.into_iter().min_by(|a, b| a.1.total_cmp(&b.1));
        match kind {
            Kind::DowelPin => best(inch.iter().flat_map(|i| pins(*i)).map(|p| (p.0.to_string(), (p.1 - hole).abs())).collect()),
            Kind::BallBearing => best(inch.iter().flat_map(|i| bearings(*i)).map(|b| (b.0.to_string(), (b.2 - hole).abs())).collect()),
            // Nominal, tapped and normal clearance first; close and loose
            // clearances count a little less.
            k => best(inch.iter().flat_map(|i| threads(*i)).filter(|m| k.fits(m)).map(|m| (m.name.to_string(), [(m.d, 0.0), (m.holes[0], tap), (m.holes[1], 0.02 + clear), (m.holes[2], clear), (m.holes[3], 0.05 + clear)].iter().map(|(x, p)| (x - hole).abs() + p).fold(f64::MAX, f64::min))).collect()),
        }
    }

    /// The bearing that fits on a shaft of this diameter (its bore).
    pub fn bearing_for_shaft(shaft: f64) -> Option<(String, f64)> {
        Spec::bearing_for_shaft_in(shaft, None)
    }

    pub fn bearing_for_shaft_in(shaft: f64, st: Option<Standard>) -> Option<(String, f64)> {
        let inch: Vec<bool> = match st {
            Some(s) => vec![s.inch()],
            None => vec![false, true],
        };
        inch.iter().flat_map(|i| bearings(*i)).map(|b| (b.0.to_string(), (b.1 - shaft).abs())).min_by(|a, b| a.1.total_cmp(&b.1))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_standard_has_its_numbers_and_sizes() {
        for st in Standard::ALL {
            let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(|k| k.made_in(st)).collect();
            // Enough for a bolted joint in each.
            for k in [Kind::SocketHeadCapScrew, Kind::HexScrew, Kind::HexNut, Kind::Washer] {
                assert!(kinds.contains(&k), "{st:?} {k:?}");
            }
            for k in kinds {
                let s = Spec::default_in(k, st);
                assert_eq!(s.standard(), st, "{st:?} {k:?}");
                assert!(s.valid().is_ok(), "{st:?} {k:?} {:?}", s.valid());
                assert!(s.name().contains(k.standard_in(st)), "{}", s.name());
                assert!(s.document().is_ok(), "{}", s.name());
                assert!(!k.sizes_in(st).is_empty());
            }
            assert_eq!(Standard::parse(st.label()), Some(st));
        }
        assert_eq!(Spec::default_in(Kind::SocketHeadCapScrew, Standard::Din).name(), "Socket Head Cap Screw DIN 912 M5 x 16");
        assert_eq!(Spec::default_in(Kind::HexNut, Standard::Gb).name(), "Hex Nut GB/T 6170 M5");
        assert!(!Kind::ButtonHeadScrew.made_in(Standard::Din));
        assert_eq!(Kind::parse("DIN 912"), Some(Kind::SocketHeadCapScrew));
        assert_eq!(Kind::parse("jis b 1181"), Some(Kind::HexNut));
    }

    #[test]
    fn din_and_jis_hexagons_are_their_own() {
        let iso = Spec::new(Kind::HexNut, "M10", 0.0);
        let din = iso.clone().in_std(Standard::Din);
        let jis = iso.clone().in_std(Standard::Jis);
        let flats = |s: &Spec| s.outside() * 30f64.to_radians().cos();
        assert!((flats(&iso) - 16.0).abs() < 1e-9);
        assert!((flats(&din) - 17.0).abs() < 1e-9);
        assert!((flats(&jis) - 17.0).abs() < 1e-9);
        // DIN 934 nuts are 0.8 d high; ISO 4032 ones higher.
        assert!((din.height() - 8.0).abs() < 1e-9 && iso.height() > 8.0);
        assert!((jis.height() - iso.height()).abs() < 1e-9);
        // The same size of two standards is two parts.
        assert_ne!(iso, din);
        // Inch sizes stay ANSI whatever standard is asked.
        assert_eq!(Spec::new(Kind::HexNut, "1/4-20", 0.0).in_std(Standard::Din).standard(), Standard::Ansi);
        // Sized for a hole in a metric standard: metric sizes only.
        assert_eq!(Spec::size_for_hole_in(Kind::SocketHeadCapScrew, 6.6, Some(Standard::Jis)).unwrap().0, "M6");
        // Saved before there were standards: ISO, and saved the same way.
        let old: Spec = serde_json::from_str(r#"{"kind": "HexNut", "size": "M10"}"#).unwrap();
        assert_eq!(old.standard(), Standard::Iso);
        assert!(!serde_json::to_string(&old).unwrap().contains("standard"));
        assert!(serde_json::to_string(&din).unwrap().contains("Din"));
    }
}
