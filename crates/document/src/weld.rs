//! Weldments, as in SolidWorks: the profiles of structural members (tubes,
//! pipes, angles, channels, beams and bars), their sizes, and their shapes.
//!
//! Profiles come by standard, as SolidWorks' weldment profile folders:
//! ISO (square and rectangular hollow sections of EN 10219, pipes of
//! EN 10220, angles of EN 10056, UPN channels and IPE beams of EN 10365, flat
//! and round bars), ANSI Inch (HSS, Schedule 40 pipe, C channels, S and W
//! beams), AS, BSI, CISC, DIN, GB, IS, JIS and KS. A standard without its
//! own sizes of a shape has the ISO ones.

use glam::DVec2;
use serde::{Deserialize, Serialize};

use crate::profile::{Region, Seg};

/// The standard of a profile.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Standard {
    #[default]
    Iso,
    AnsiInch,
    As,
    Bsi,
    Cisc,
    Din,
    Gb,
    Is,
    Jis,
    Ks,
}

impl Standard {
    /// In the order of the list.
    pub const ALL: [Standard; 10] = [Standard::AnsiInch, Standard::As, Standard::Bsi, Standard::Cisc, Standard::Din, Standard::Gb, Standard::Is, Standard::Iso, Standard::Jis, Standard::Ks];

    pub fn label(self) -> &'static str {
        match self {
            Standard::Iso => "ISO",
            Standard::AnsiInch => "ANSI Inch",
            Standard::As => "AS",
            Standard::Bsi => "BSI",
            Standard::Cisc => "CISC",
            Standard::Din => "DIN",
            Standard::Gb => "GB",
            Standard::Is => "IS",
            Standard::Jis => "JIS",
            Standard::Ks => "KS",
        }
    }

    /// "iso", "ansi", "din"...
    pub fn parse(text: &str) -> Option<Standard> {
        let t = text.trim().to_lowercase().replace(['_', '-'], " ");
        Standard::ALL.into_iter().find(|s| s.label().to_lowercase() == t || format!("{s:?}").to_lowercase() == t.replace(' ', "")).or(match t.as_str() {
            "ansi" | "inch" | "aisc" | "us" => Some(Standard::AnsiInch),
            "metric" | "en" => Some(Standard::Iso),
            _ => None,
        })
    }

    fn is_iso(&self) -> bool {
        *self == Standard::Iso
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Shape {
    #[default]
    SquareTube,
    RectTube,
    Pipe,
    Angle,
    Channel,
    Beam,
    FlatBar,
    RoundBar,
}

impl Shape {
    pub const ALL: [Shape; 8] = [Shape::SquareTube, Shape::RectTube, Shape::Pipe, Shape::Angle, Shape::Channel, Shape::Beam, Shape::FlatBar, Shape::RoundBar];

    pub fn label(self) -> &'static str {
        match self {
            Shape::SquareTube => "Square tube",
            Shape::RectTube => "Rectangular tube",
            Shape::Pipe => "Pipe",
            Shape::Angle => "Angle iron",
            Shape::Channel => "C channel (UPN)",
            Shape::Beam => "I beam (IPE)",
            Shape::FlatBar => "Flat bar",
            Shape::RoundBar => "Round bar",
        }
    }

    /// Its name in a standard, with the series it has: "I beam (S, W)".
    pub fn label_in(self, st: Standard) -> String {
        use Standard::*;
        let series = match (self, st) {
            (Shape::Channel, Iso | Din) => "UPN",
            (Shape::Channel, AnsiInch | Cisc) => "C",
            (Shape::Channel, As | Bsi) => "PFC",
            (Shape::Channel, Gb) => "[",
            (Shape::Channel, Is) => "ISMC",
            (Shape::Beam, Iso) => "IPE",
            (Shape::Beam, Din) => "IPE, HEA, HEB",
            (Shape::Beam, AnsiInch) => "S, W",
            (Shape::Beam, Cisc) => "W",
            (Shape::Beam, Bsi) => "UB, UC",
            (Shape::Beam, As) => "UB",
            (Shape::Beam, Gb) => "I",
            (Shape::Beam, Is) => "ISMB",
            (Shape::Beam, Jis | Ks) => "I, H",
            (Shape::SquareTube | Shape::RectTube, AnsiInch | Cisc) => "HSS",
            (Shape::Pipe, AnsiInch) => "Sch 40",
            _ => "",
        };
        let name = match self {
            Shape::Channel => "C channel",
            Shape::Beam => "I beam",
            s => s.label(),
        };
        if series.is_empty() { name.to_string() } else { format!("{name} ({series})") }
    }

    /// For the cut list, as a shop writes it.
    pub fn short(self) -> &'static str {
        match self {
            Shape::SquareTube => "SHS",
            Shape::RectTube => "RHS",
            Shape::Pipe => "PIPE",
            Shape::Angle => "L",
            Shape::Channel => "UPN",
            Shape::Beam => "IPE",
            Shape::FlatBar => "FLAT BAR",
            Shape::RoundBar => "ROUND BAR",
        }
    }

    /// The ISO sizes there are, by name.
    pub fn sizes(self) -> Vec<&'static str> {
        self.sizes_in(Standard::Iso)
    }

    /// The sizes of a standard, by name.
    pub fn sizes_in(self, st: Standard) -> Vec<&'static str> {
        table(st, self).iter().map(|s| s.0).collect()
    }

    pub fn parse(s: &str) -> Option<Shape> {
        let t = s.trim().to_lowercase();
        Shape::ALL.into_iter().find(|k| k.label().to_lowercase() == t || k.short().to_lowercase() == t || format!("{k:?}").to_lowercase() == t.replace([' ', '_', '-'], "")).or(match t.as_str() {
            "square" | "square tube" | "tube" | "box" => Some(Shape::SquareTube),
            "rectangular" | "rectangle tube" | "rectangular tube" => Some(Shape::RectTube),
            "round tube" | "tube round" | "pipe" => Some(Shape::Pipe),
            "angle" | "l" | "angle bar" => Some(Shape::Angle),
            "channel" | "c channel" | "c" => Some(Shape::Channel),
            "beam" | "i beam" | "i-beam" | "ibeam" | "h beam" => Some(Shape::Beam),
            "flat" | "flat bar" | "plate" => Some(Shape::FlatBar),
            "round" | "round bar" | "rod" => Some(Shape::RoundBar),
            _ => None,
        })
    }
}

/// Name and numbers of each size. Tubes: width, height, wall; pipes:
/// outside diameter, wall; angles: leg, leg, thickness; channels and beams:
/// height, flange width, web, flange; bars: width, thickness or diameter.
fn iso_table(s: Shape) -> &'static [Row] {
    match s {
        Shape::SquareTube => &[
            ("20 x 20 x 2", [20., 20., 2., 0.]),
            ("25 x 25 x 2", [25., 25., 2., 0.]),
            ("30 x 30 x 3", [30., 30., 3., 0.]),
            ("40 x 40 x 3", [40., 40., 3., 0.]),
            ("50 x 50 x 4", [50., 50., 4., 0.]),
            ("60 x 60 x 4", [60., 60., 4., 0.]),
            ("80 x 80 x 5", [80., 80., 5., 0.]),
            ("100 x 100 x 5", [100., 100., 5., 0.]),
            ("120 x 120 x 6", [120., 120., 6., 0.]),
        ],
        Shape::RectTube => &[
            ("40 x 20 x 2", [40., 20., 2., 0.]),
            ("50 x 30 x 3", [50., 30., 3., 0.]),
            ("60 x 40 x 3", [60., 40., 3., 0.]),
            ("80 x 40 x 4", [80., 40., 4., 0.]),
            ("100 x 50 x 4", [100., 50., 4., 0.]),
            ("120 x 60 x 5", [120., 60., 5., 0.]),
            ("150 x 100 x 6", [150., 100., 6., 0.]),
        ],
        Shape::Pipe => &[
            ("21.3 x 2.6", [21.3, 2.6, 0., 0.]),
            ("26.9 x 2.6", [26.9, 2.6, 0., 0.]),
            ("33.7 x 3.2", [33.7, 3.2, 0., 0.]),
            ("42.4 x 3.2", [42.4, 3.2, 0., 0.]),
            ("48.3 x 3.2", [48.3, 3.2, 0., 0.]),
            ("60.3 x 3.6", [60.3, 3.6, 0., 0.]),
            ("76.1 x 3.6", [76.1, 3.6, 0., 0.]),
            ("88.9 x 4", [88.9, 4.0, 0., 0.]),
            ("114.3 x 4.5", [114.3, 4.5, 0., 0.]),
        ],
        Shape::Angle => &[
            ("20 x 20 x 3", [20., 20., 3., 0.]),
            ("25 x 25 x 3", [25., 25., 3., 0.]),
            ("30 x 30 x 3", [30., 30., 3., 0.]),
            ("40 x 40 x 4", [40., 40., 4., 0.]),
            ("50 x 50 x 5", [50., 50., 5., 0.]),
            ("60 x 60 x 6", [60., 60., 6., 0.]),
            ("75 x 75 x 8", [75., 75., 8., 0.]),
            ("100 x 100 x 10", [100., 100., 10., 0.]),
        ],
        Shape::Channel => &[
            ("UPN 50", [50., 38., 5., 7.]),
            ("UPN 65", [65., 42., 5.5, 7.5]),
            ("UPN 80", [80., 45., 6., 8.]),
            ("UPN 100", [100., 50., 6., 8.5]),
            ("UPN 120", [120., 55., 7., 9.]),
            ("UPN 140", [140., 60., 7., 10.]),
            ("UPN 160", [160., 65., 7.5, 10.5]),
            ("UPN 200", [200., 75., 8.5, 11.5]),
        ],
        Shape::Beam => &[
            ("IPE 80", [80., 46., 3.8, 5.2]),
            ("IPE 100", [100., 55., 4.1, 5.7]),
            ("IPE 120", [120., 64., 4.4, 6.3]),
            ("IPE 140", [140., 73., 4.7, 6.9]),
            ("IPE 160", [160., 82., 5., 7.4]),
            ("IPE 180", [180., 91., 5.3, 8.]),
            ("IPE 200", [200., 100., 5.6, 8.5]),
            ("IPE 240", [240., 120., 6.2, 9.8]),
        ],
        Shape::FlatBar => &[
            ("20 x 5", [20., 5., 0., 0.]),
            ("30 x 5", [30., 5., 0., 0.]),
            ("40 x 6", [40., 6., 0., 0.]),
            ("50 x 8", [50., 8., 0., 0.]),
            ("60 x 10", [60., 10., 0., 0.]),
            ("80 x 10", [80., 10., 0., 0.]),
            ("100 x 12", [100., 12., 0., 0.]),
        ],
        Shape::RoundBar => &[("10", [10., 0., 0., 0.]), ("12", [12., 0., 0., 0.]), ("16", [16., 0., 0., 0.]), ("20", [20., 0., 0., 0.]), ("25", [25., 0., 0., 0.]), ("30", [30., 0., 0., 0.]), ("40", [40., 0., 0., 0.])],
    }
}

type Row = (&'static str, [f64; 4]);

/// The sizes of a shape in a standard, in mm (the inch ones are written in
/// inches).
fn table(st: Standard, s: Shape) -> Vec<Row> {
    if st == Standard::AnsiInch {
        return ansi_table(s).iter().map(|(n, v)| (*n, v.map(|x| x * 25.4))).collect();
    }
    let own = match st {
        Standard::Din if s == Shape::Beam => return iso_table(s).iter().chain(DIN_HE).copied().collect(),
        Standard::Jis | Standard::Ks => jis_table(s),
        Standard::Gb => gb_table(s),
        Standard::Bsi => bsi_table(s),
        Standard::As => as_table(s),
        Standard::Cisc => cisc_table(s),
        Standard::Is => is_table(s),
        _ => None,
    };
    own.unwrap_or_else(|| iso_table(s)).to_vec()
}

/// A profile of a given size.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    /// ISO when left out (files from before standards).
    #[serde(default, skip_serializing_if = "Standard::is_iso")]
    pub standard: Standard,
    pub shape: Shape,
    pub size: String,
    /// One the user drew: then `shape` means nothing, and `size` is its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Box<OwnProfile>>,
}

/// A profile drawn by the user. Its shape is kept with it, so that a part
/// does not need the computer it was made on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnProfile {
    /// Where it is listed: beside the standards, and the type in it.
    pub folder: String,
    pub kind: String,
    /// The line of the member goes through its origin.
    pub region: Region,
}

impl Profile {
    /// An ISO profile.
    pub fn new(shape: Shape, size: &str) -> Profile {
        Profile::of(Standard::Iso, shape, size)
    }

    pub fn of(standard: Standard, shape: Shape, size: &str) -> Profile {
        Profile { standard, shape, size: size.into(), own: None }
    }

    /// One drawn in a sketch: a single closed outline, with holes or without.
    /// The line of the member goes through the origin of the sketch, or
    /// through the middle of the profile.
    pub fn drawn(sketch: &crate::sketch::Sketch, folder: &str, kind: &str, name: &str, centered: bool) -> Result<Profile, String> {
        let all = crate::profile::regions(sketch);
        let [one] = &all[..] else {
            return Err(if all.is_empty() { "The sketch has no closed outline.".into() } else { "The sketch must have one closed outline. Holes in it are fine.".to_string() });
        };
        let mut region = one.clone();
        if centered {
            let (lo, hi) = bounds(&region);
            let by = -(lo + hi) / 2.0;
            let moved = |l: &mut Vec<Seg>| l.iter_mut().for_each(|s| *s = s.moved(by));
            moved(&mut region.outer);
            region.holes.iter_mut().for_each(moved);
        }
        Ok(Profile { size: name.trim().into(), own: Some(Box::new(OwnProfile { folder: folder.trim().into(), kind: kind.trim().into(), region })), ..Default::default() })
    }

    /// The box around it, seen from the line of the member.
    pub fn bounds(&self) -> Result<(DVec2, DVec2), String> {
        match &self.own {
            Some(o) => Ok(bounds(&o.region)),
            None => self.half().map(|h| (-h, h)),
        }
    }

    fn numbers(&self) -> Result<[f64; 4], String> {
        let want = self.size.trim().to_lowercase().replace(['×', '*'], "x").split_whitespace().collect::<Vec<_>>().join(" ");
        table(self.standard, self.shape)
            .iter()
            .find(|s| s.0.to_lowercase() == want || s.0.to_lowercase().replace(' ', "") == want.replace(' ', ""))
            .map(|s| s.1)
            .ok_or_else(|| format!("There is no {} {} {}. Sizes: {}.", self.standard.label(), self.shape.label_in(self.standard), self.size, self.shape.sizes_in(self.standard).join(", ")))
    }

    /// "SHS 40 x 40 x 3", "HSS 2 x 2 x 1/4".
    pub fn description(&self) -> String {
        if let Some(o) = &self.own {
            let named = o.kind.is_empty() || self.size.to_lowercase().starts_with(&o.kind.to_lowercase());
            return if named { self.size.clone() } else { format!("{} {}", o.kind, self.size) };
        }
        let inchy = matches!(self.standard, Standard::AnsiInch | Standard::Cisc);
        match self.shape {
            Shape::Channel | Shape::Beam => self.size.clone(),
            Shape::Pipe => format!("PIPE {}", self.size),
            Shape::SquareTube | Shape::RectTube if inchy => format!("HSS {}", self.size),
            s => format!("{} {}", s.short(), self.size),
        }
    }

    /// Half the width and height of the box around it.
    pub fn half(&self) -> Result<DVec2, String> {
        if let Some(o) = &self.own {
            let (lo, hi) = bounds(&o.region);
            return Ok((hi - lo) / 2.0);
        }
        let n = self.numbers()?;
        Ok(match self.shape {
            Shape::Pipe | Shape::RoundBar => DVec2::splat(n[0] / 2.0),
            Shape::Channel | Shape::Beam => DVec2::new(n[1] / 2.0, n[0] / 2.0),
            _ => DVec2::new(n[0] / 2.0, n[1] / 2.0),
        })
    }

    /// The shape, centered on the middle of the box around it, its height
    /// along y. (One that was drawn: as it was drawn.)
    pub fn region(&self) -> Result<Region, String> {
        if let Some(o) = &self.own {
            return Ok(o.region.clone());
        }
        let n = self.numbers()?;
        let v = DVec2::new;
        Ok(match self.shape {
            Shape::SquareTube | Shape::RectTube => {
                let (w, h, t) = (n[0], n[1], n[2]);
                Region { outer: rounded(w, h, 2.0 * t), holes: vec![reversed(rounded(w - 2.0 * t, h - 2.0 * t, t))] }
            }
            Shape::Pipe => Region { outer: vec![Seg::Circle { center: DVec2::ZERO, radius: n[0] / 2.0 }], holes: vec![vec![Seg::Circle { center: DVec2::ZERO, radius: n[0] / 2.0 - n[1] }]] },
            Shape::RoundBar => Region { outer: vec![Seg::Circle { center: DVec2::ZERO, radius: n[0] / 2.0 }], holes: vec![] },
            Shape::FlatBar => Region { outer: polygon(&[v(-n[0] / 2.0, -n[1] / 2.0), v(n[0] / 2.0, -n[1] / 2.0), v(n[0] / 2.0, n[1] / 2.0), v(-n[0] / 2.0, n[1] / 2.0)]), holes: vec![] },
            Shape::Angle => {
                // The corner at the lower left; legs along +x and +y.
                let (a, b, t) = (n[0], n[1], n[2]);
                let o = v(-a / 2.0, -b / 2.0);
                Region { outer: polygon(&[o, o + v(a, 0.0), o + v(a, t), o + v(t, t), o + v(t, b), o + v(0.0, b)]), holes: vec![] }
            }
            Shape::Channel => {
                // The web at the left; the flanges open to +x.
                let (h, b, tw, tf) = (n[0], n[1], n[2], n[3]);
                let o = v(-b / 2.0, -h / 2.0);
                Region { outer: polygon(&[o, o + v(b, 0.0), o + v(b, tf), o + v(tw, tf), o + v(tw, h - tf), o + v(b, h - tf), o + v(b, h), o + v(0.0, h)]), holes: vec![] }
            }
            Shape::Beam => {
                let (h, b, tw, tf) = (n[0] / 2.0, n[1] / 2.0, n[2] / 2.0, n[3]);
                Region {
                    outer: polygon(&[v(-b, -h), v(b, -h), v(b, -h + tf), v(tw, -h + tf), v(tw, h - tf), v(b, h - tf), v(b, h), v(-b, h), v(-b, h - tf), v(-tw, h - tf), v(-tw, -h + tf), v(-b, -h + tf)]),
                    holes: vec![],
                }
            }
        })
    }

    /// The outline only, filled: what other members are trimmed against.
    pub fn envelope(&self) -> Result<Region, String> {
        Ok(Region { outer: self.region()?.outer, holes: vec![] })
    }

    /// Area of the section, mm².
    pub fn area(&self) -> Result<f64, String> {
        let r = self.region()?;
        let a = |l: &Vec<Seg>| crate::profile::signed_area(&crate::profile::loop_polygon(l)).abs();
        Ok(a(&r.outer) - r.holes.iter().map(a).sum::<f64>())
    }
}

fn bounds(r: &Region) -> (DVec2, DVec2) {
    crate::profile::loop_polygon(&r.outer).into_iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), q| (a.min(q), b.max(q)))
}

fn polygon(p: &[DVec2]) -> Vec<Seg> {
    (0..p.len()).map(|i| Seg::Line(p[i], p[(i + 1) % p.len()])).collect()
}

pub fn reversed(l: Vec<Seg>) -> Vec<Seg> {
    l.into_iter()
        .rev()
        .map(|s| match s {
            Seg::Line(a, b) => Seg::Line(b, a),
            Seg::Arc { start, mid, end, center } => Seg::Arc { start: end, mid, end: start, center },
            Seg::Spline { mut pts, closed } => {
                pts.reverse();
                Seg::Spline { pts, closed }
            }
            other => other,
        })
        .collect()
}

/// A rectangle with round corners, counterclockwise.
fn rounded(w: f64, h: f64, r: f64) -> Vec<Seg> {
    let (x, y) = (w / 2.0, h / 2.0);
    let r = r.min(x).min(y);
    let v = DVec2::new;
    if r < 1e-9 {
        return polygon(&[v(-x, -y), v(x, -y), v(x, y), v(-x, y)]);
    }
    let mut out = vec![];
    // Corners: center, and the angle the arc starts at.
    let corners = [(v(x - r, -y + r), -90f64), (v(x - r, y - r), 0.0), (v(-x + r, y - r), 90.0), (v(-x + r, -y + r), 180.0)];
    let at = |c: DVec2, deg: f64| c + DVec2::from_angle(deg.to_radians()) * r;
    for (i, (c, a)) in corners.iter().enumerate() {
        out.push(Seg::Arc { start: at(*c, *a), mid: at(*c, a + 45.0), end: at(*c, a + 90.0), center: *c });
        let (n, b) = corners[(i + 1) % 4];
        out.push(Seg::Line(at(*c, a + 90.0), at(n, b)));
    }
    out
}

/// Wide flange beams of DIN 1025 (HEA, HEB), beside the IPE.
#[rustfmt::skip]
const DIN_HE: &[Row] = &[
    ("HEA 100", [96., 100., 5., 8.]), ("HEA 120", [114., 120., 5., 8.]), ("HEA 140", [133., 140., 5.5, 8.5]), ("HEA 160", [152., 160., 6., 9.]), ("HEA 200", [190., 200., 6.5, 10.]),
    ("HEB 100", [100., 100., 6., 10.]), ("HEB 120", [120., 120., 6.5, 11.]), ("HEB 140", [140., 140., 7., 12.]), ("HEB 160", [160., 160., 8., 13.]), ("HEB 200", [200., 200., 9., 15.]),
];

/// ANSI Inch, in inches: HSS tubes, Schedule 40 pipe, angles, American
/// Standard channels, S and W beams, bars.
#[rustfmt::skip]
fn ansi_table(s: Shape) -> &'static [Row] {
    match s {
        Shape::SquareTube => &[
            ("1 x 1 x 1/8", [1., 1., 0.125, 0.]), ("1-1/2 x 1-1/2 x 1/8", [1.5, 1.5, 0.125, 0.]), ("2 x 2 x 1/8", [2., 2., 0.125, 0.]), ("2 x 2 x 1/4", [2., 2., 0.25, 0.]),
            ("3 x 3 x 3/16", [3., 3., 0.1875, 0.]), ("3 x 3 x 1/4", [3., 3., 0.25, 0.]), ("4 x 4 x 1/4", [4., 4., 0.25, 0.]), ("5 x 5 x 5/16", [5., 5., 0.3125, 0.]), ("6 x 6 x 3/8", [6., 6., 0.375, 0.]),
        ],
        Shape::RectTube => &[
            ("2 x 1 x 1/8", [2., 1., 0.125, 0.]), ("3 x 2 x 3/16", [3., 2., 0.1875, 0.]), ("4 x 2 x 1/4", [4., 2., 0.25, 0.]), ("4 x 3 x 1/4", [4., 3., 0.25, 0.]),
            ("6 x 3 x 1/4", [6., 3., 0.25, 0.]), ("6 x 4 x 1/4", [6., 4., 0.25, 0.]), ("8 x 4 x 3/8", [8., 4., 0.375, 0.]),
        ],
        Shape::Pipe => &[
            ("1/2 SCH 40", [0.840, 0.109, 0., 0.]), ("3/4 SCH 40", [1.050, 0.113, 0., 0.]), ("1 SCH 40", [1.315, 0.133, 0., 0.]), ("1-1/4 SCH 40", [1.660, 0.140, 0., 0.]), ("1-1/2 SCH 40", [1.900, 0.145, 0., 0.]),
            ("2 SCH 40", [2.375, 0.154, 0., 0.]), ("2-1/2 SCH 40", [2.875, 0.203, 0., 0.]), ("3 SCH 40", [3.5, 0.216, 0., 0.]), ("4 SCH 40", [4.5, 0.237, 0., 0.]), ("6 SCH 40", [6.625, 0.280, 0., 0.]),
        ],
        Shape::Angle => &[
            ("1 x 1 x 1/8", [1., 1., 0.125, 0.]), ("1-1/2 x 1-1/2 x 3/16", [1.5, 1.5, 0.1875, 0.]), ("2 x 2 x 1/4", [2., 2., 0.25, 0.]), ("2-1/2 x 2-1/2 x 1/4", [2.5, 2.5, 0.25, 0.]),
            ("3 x 2 x 1/4", [3., 2., 0.25, 0.]), ("3 x 3 x 1/4", [3., 3., 0.25, 0.]), ("4 x 3 x 3/8", [4., 3., 0.375, 0.]), ("4 x 4 x 3/8", [4., 4., 0.375, 0.]), ("6 x 6 x 1/2", [6., 6., 0.5, 0.]),
        ],
        Shape::Channel => &[
            ("C3 x 4.1", [3., 1.410, 0.170, 0.273]), ("C4 x 5.4", [4., 1.584, 0.184, 0.296]), ("C5 x 6.7", [5., 1.750, 0.190, 0.320]), ("C6 x 8.2", [6., 1.920, 0.200, 0.343]),
            ("C8 x 11.5", [8., 2.260, 0.220, 0.390]), ("C10 x 15.3", [10., 2.600, 0.240, 0.436]), ("C12 x 20.7", [12., 2.942, 0.282, 0.501]),
        ],
        Shape::Beam => &[
            ("S3 x 5.7", [3., 2.330, 0.170, 0.260]), ("S4 x 7.7", [4., 2.663, 0.193, 0.293]), ("S5 x 10", [5., 3.004, 0.214, 0.326]), ("S6 x 12.5", [6., 3.332, 0.232, 0.359]),
            ("S8 x 18.4", [8., 4.001, 0.271, 0.426]), ("S10 x 25.4", [10., 4.661, 0.311, 0.491]),
            ("W4 x 13", [4.16, 4.06, 0.280, 0.345]), ("W6 x 15", [5.99, 5.99, 0.230, 0.260]), ("W8 x 31", [8., 8., 0.285, 0.435]), ("W10 x 33", [9.73, 7.96, 0.290, 0.435]), ("W12 x 26", [12.2, 6.49, 0.230, 0.380]),
        ],
        Shape::FlatBar => &[
            ("1 x 1/8", [1., 0.125, 0., 0.]), ("1 x 1/4", [1., 0.25, 0., 0.]), ("1-1/2 x 1/4", [1.5, 0.25, 0., 0.]), ("2 x 1/4", [2., 0.25, 0., 0.]),
            ("2 x 3/8", [2., 0.375, 0., 0.]), ("3 x 1/4", [3., 0.25, 0., 0.]), ("3 x 1/2", [3., 0.5, 0., 0.]), ("4 x 1/2", [4., 0.5, 0., 0.]),
        ],
        Shape::RoundBar => &[
            ("1/4", [0.25, 0., 0., 0.]), ("3/8", [0.375, 0., 0., 0.]), ("1/2", [0.5, 0., 0., 0.]), ("5/8", [0.625, 0., 0., 0.]), ("3/4", [0.75, 0., 0., 0.]),
            ("1", [1., 0., 0., 0.]), ("1-1/4", [1.25, 0., 0., 0.]), ("1-1/2", [1.5, 0., 0., 0.]), ("2", [2., 0., 0., 0.]),
        ],
    }
}

/// JIS (and KS, the same sizes): STKR tubes, STK pipes, angles, channels,
/// I and H beams of JIS G 3192, flat and round bars.
#[rustfmt::skip]
fn jis_table(s: Shape) -> Option<&'static [Row]> {
    Some(match s {
        Shape::SquareTube => &[
            ("50 x 50 x 2.3", [50., 50., 2.3, 0.]), ("50 x 50 x 3.2", [50., 50., 3.2, 0.]), ("60 x 60 x 2.3", [60., 60., 2.3, 0.]), ("75 x 75 x 3.2", [75., 75., 3.2, 0.]),
            ("100 x 100 x 3.2", [100., 100., 3.2, 0.]), ("100 x 100 x 4.5", [100., 100., 4.5, 0.]), ("125 x 125 x 4.5", [125., 125., 4.5, 0.]), ("150 x 150 x 6", [150., 150., 6., 0.]),
        ],
        Shape::RectTube => &[
            ("60 x 30 x 2.3", [60., 30., 2.3, 0.]), ("75 x 45 x 2.3", [75., 45., 2.3, 0.]), ("100 x 50 x 3.2", [100., 50., 3.2, 0.]), ("125 x 75 x 4.5", [125., 75., 4.5, 0.]),
            ("150 x 100 x 4.5", [150., 100., 4.5, 0.]), ("200 x 100 x 6", [200., 100., 6., 0.]),
        ],
        Shape::Pipe => &[
            ("27.2 x 2.3", [27.2, 2.3, 0., 0.]), ("34 x 2.3", [34., 2.3, 0., 0.]), ("42.7 x 2.3", [42.7, 2.3, 0., 0.]), ("48.6 x 2.3", [48.6, 2.3, 0., 0.]), ("60.5 x 3.2", [60.5, 3.2, 0., 0.]),
            ("76.3 x 3.2", [76.3, 3.2, 0., 0.]), ("89.1 x 3.2", [89.1, 3.2, 0., 0.]), ("101.6 x 4", [101.6, 4., 0., 0.]), ("114.3 x 4.5", [114.3, 4.5, 0., 0.]),
        ],
        Shape::Angle => &[
            ("25 x 25 x 3", [25., 25., 3., 0.]), ("30 x 30 x 3", [30., 30., 3., 0.]), ("40 x 40 x 3", [40., 40., 3., 0.]), ("40 x 40 x 5", [40., 40., 5., 0.]), ("50 x 50 x 4", [50., 50., 4., 0.]),
            ("50 x 50 x 6", [50., 50., 6., 0.]), ("65 x 65 x 6", [65., 65., 6., 0.]), ("75 x 75 x 6", [75., 75., 6., 0.]), ("75 x 75 x 9", [75., 75., 9., 0.]), ("90 x 90 x 7", [90., 90., 7., 0.]), ("100 x 100 x 10", [100., 100., 10., 0.]),
        ],
        Shape::Channel => &[
            ("C 75 x 40 x 5 x 7", [75., 40., 5., 7.]), ("C 100 x 50 x 5 x 7.5", [100., 50., 5., 7.5]), ("C 125 x 65 x 6 x 8", [125., 65., 6., 8.]),
            ("C 150 x 75 x 6.5 x 10", [150., 75., 6.5, 10.]), ("C 200 x 80 x 7.5 x 11", [200., 80., 7.5, 11.]), ("C 250 x 90 x 9 x 13", [250., 90., 9., 13.]),
        ],
        Shape::Beam => &[
            ("I 100 x 75 x 5 x 8", [100., 75., 5., 8.]), ("I 125 x 75 x 5.5 x 9.5", [125., 75., 5.5, 9.5]), ("I 150 x 75 x 5.5 x 9.5", [150., 75., 5.5, 9.5]), ("I 200 x 100 x 7 x 10", [200., 100., 7., 10.]),
            ("H 100 x 100 x 6 x 8", [100., 100., 6., 8.]), ("H 125 x 125 x 6.5 x 9", [125., 125., 6.5, 9.]), ("H 150 x 150 x 7 x 10", [150., 150., 7., 10.]), ("H 200 x 200 x 8 x 12", [200., 200., 8., 12.]),
            ("H 150 x 75 x 5 x 7", [150., 75., 5., 7.]), ("H 200 x 100 x 5.5 x 8", [200., 100., 5.5, 8.]), ("H 250 x 125 x 6 x 9", [250., 125., 6., 9.]),
        ],
        Shape::FlatBar => &[
            ("25 x 4.5", [25., 4.5, 0., 0.]), ("32 x 6", [32., 6., 0., 0.]), ("38 x 6", [38., 6., 0., 0.]), ("50 x 6", [50., 6., 0., 0.]),
            ("50 x 9", [50., 9., 0., 0.]), ("65 x 9", [65., 9., 0., 0.]), ("75 x 9", [75., 9., 0., 0.]), ("100 x 12", [100., 12., 0., 0.]),
        ],
        Shape::RoundBar => &[("9", [9., 0., 0., 0.]), ("13", [13., 0., 0., 0.]), ("16", [16., 0., 0., 0.]), ("19", [19., 0., 0., 0.]), ("22", [22., 0., 0., 0.]), ("25", [25., 0., 0., 0.]), ("32", [32., 0., 0., 0.])],
    })
}

/// GB: angles, channels and I beams of GB/T 706; the rest as ISO.
#[rustfmt::skip]
fn gb_table(s: Shape) -> Option<&'static [Row]> {
    Some(match s {
        Shape::Angle => &[
            ("25 x 25 x 3", [25., 25., 3., 0.]), ("30 x 30 x 3", [30., 30., 3., 0.]), ("40 x 40 x 4", [40., 40., 4., 0.]), ("50 x 50 x 5", [50., 50., 5., 0.]),
            ("63 x 63 x 6", [63., 63., 6., 0.]), ("75 x 75 x 8", [75., 75., 8., 0.]), ("80 x 80 x 8", [80., 80., 8., 0.]), ("100 x 100 x 10", [100., 100., 10., 0.]),
        ],
        Shape::Channel => &[
            ("[5", [50., 37., 4.5, 7.]), ("[6.3", [63., 40., 4.8, 7.5]), ("[8", [80., 43., 5., 8.]), ("[10", [100., 48., 5.3, 8.5]),
            ("[12.6", [126., 53., 5.5, 9.]), ("[14a", [140., 58., 6., 9.5]), ("[16a", [160., 63., 6.5, 10.]), ("[20a", [200., 73., 7., 11.]),
        ],
        Shape::Beam => &[
            ("I10", [100., 68., 4.5, 7.6]), ("I12.6", [126., 74., 5., 8.4]), ("I14", [140., 80., 5.5, 9.1]), ("I16", [160., 88., 6., 9.9]),
            ("I18", [180., 94., 6.5, 10.7]), ("I20a", [200., 100., 7., 11.4]), ("I22a", [220., 110., 7.5, 12.3]),
        ],
        _ => return None,
    })
}

/// BSI: angles, parallel flange channels, universal beams and columns; the
/// hollow sections and bars as ISO.
#[rustfmt::skip]
fn bsi_table(s: Shape) -> Option<&'static [Row]> {
    Some(match s {
        Shape::Angle => &[
            ("25 x 25 x 3", [25., 25., 3., 0.]), ("30 x 30 x 3", [30., 30., 3., 0.]), ("40 x 40 x 4", [40., 40., 4., 0.]), ("50 x 50 x 5", [50., 50., 5., 0.]),
            ("60 x 60 x 6", [60., 60., 6., 0.]), ("70 x 70 x 6", [70., 70., 6., 0.]), ("80 x 80 x 8", [80., 80., 8., 0.]), ("100 x 100 x 8", [100., 100., 8., 0.]),
        ],
        Shape::Channel => &[
            ("PFC 100 x 50 x 10", [100., 50., 5., 8.5]), ("PFC 125 x 65 x 15", [125., 65., 5.5, 9.5]), ("PFC 150 x 75 x 18", [150., 75., 5.5, 10.]),
            ("PFC 180 x 75 x 20", [180., 75., 6., 10.5]), ("PFC 200 x 75 x 23", [200., 75., 6., 12.5]),
        ],
        Shape::Beam => &[
            ("UB 127 x 76 x 13", [127., 76., 4., 7.6]), ("UB 152 x 89 x 16", [152.4, 88.7, 4.5, 7.7]), ("UB 178 x 102 x 19", [177.8, 101.2, 4.8, 7.9]),
            ("UB 203 x 133 x 25", [203.2, 133.2, 5.7, 7.8]), ("UB 254 x 146 x 31", [251.4, 146.1, 6., 8.6]), ("UC 152 x 152 x 23", [152.4, 152.2, 5.8, 6.8]), ("UC 203 x 203 x 46", [203.2, 203.6, 7.2, 11.]),
        ],
        _ => return None,
    })
}

/// AS: hollow sections, equal angles, parallel flange channels, universal
/// beams, flat bars; round bars as ISO.
#[rustfmt::skip]
fn as_table(s: Shape) -> Option<&'static [Row]> {
    Some(match s {
        Shape::SquareTube => &[
            ("20 x 20 x 1.6", [20., 20., 1.6, 0.]), ("25 x 25 x 2", [25., 25., 2., 0.]), ("35 x 35 x 3", [35., 35., 3., 0.]), ("50 x 50 x 3", [50., 50., 3., 0.]),
            ("65 x 65 x 3", [65., 65., 3., 0.]), ("75 x 75 x 4", [75., 75., 4., 0.]), ("100 x 100 x 5", [100., 100., 5., 0.]),
        ],
        Shape::RectTube => &[("50 x 25 x 2", [50., 25., 2., 0.]), ("75 x 50 x 3", [75., 50., 3., 0.]), ("100 x 50 x 4", [100., 50., 4., 0.]), ("125 x 75 x 4", [125., 75., 4., 0.]), ("150 x 50 x 5", [150., 50., 5., 0.])],
        Shape::Pipe => &[
            ("26.9 x 2.6", [26.9, 2.6, 0., 0.]), ("33.7 x 3.2", [33.7, 3.2, 0., 0.]), ("42.4 x 3.2", [42.4, 3.2, 0., 0.]), ("48.3 x 3.2", [48.3, 3.2, 0., 0.]),
            ("60.3 x 3.6", [60.3, 3.6, 0., 0.]), ("76.1 x 3.6", [76.1, 3.6, 0., 0.]), ("88.9 x 4", [88.9, 4., 0., 0.]), ("114.3 x 4.8", [114.3, 4.8, 0., 0.]),
        ],
        Shape::Angle => &[
            ("25 x 25 x 3", [25., 25., 3., 0.]), ("30 x 30 x 3", [30., 30., 3., 0.]), ("40 x 40 x 3", [40., 40., 3., 0.]), ("50 x 50 x 5", [50., 50., 5., 0.]),
            ("65 x 65 x 6", [65., 65., 6., 0.]), ("75 x 75 x 6", [75., 75., 6., 0.]), ("90 x 90 x 8", [90., 90., 8., 0.]), ("100 x 100 x 8", [100., 100., 8., 0.]),
        ],
        Shape::Channel => &[("75 PFC", [75., 40., 3.8, 6.1]), ("100 PFC", [100., 50., 4.2, 6.7]), ("125 PFC", [125., 65., 4.7, 7.5]), ("150 PFC", [150., 75., 6., 9.5]), ("200 PFC", [200., 75., 6., 12.])],
        Shape::Beam => &[("150 UB 14.0", [150., 75., 5., 7.]), ("180 UB 16.1", [173., 90., 4.5, 7.]), ("200 UB 18.2", [198., 99., 4.5, 7.]), ("250 UB 25.7", [248., 124., 5., 8.]), ("310 UB 32.0", [298., 149., 5.5, 8.])],
        Shape::FlatBar => &[
            ("25 x 3", [25., 3., 0., 0.]), ("25 x 6", [25., 6., 0., 0.]), ("32 x 5", [32., 5., 0., 0.]), ("40 x 6", [40., 6., 0., 0.]),
            ("50 x 6", [50., 6., 0., 0.]), ("65 x 10", [65., 10., 0., 0.]), ("75 x 10", [75., 10., 0., 0.]), ("100 x 10", [100., 10., 0., 0.]),
        ],
        Shape::RoundBar => return None,
    })
}

/// CISC: the metric sizes of HSS, pipe, angles, C channels and W beams.
#[rustfmt::skip]
fn cisc_table(s: Shape) -> Option<&'static [Row]> {
    Some(match s {
        Shape::SquareTube => &[("51 x 51 x 4.8", [51., 51., 4.8, 0.]), ("76 x 76 x 6.4", [76., 76., 6.4, 0.]), ("102 x 102 x 6.4", [102., 102., 6.4, 0.]), ("127 x 127 x 8", [127., 127., 8., 0.]), ("152 x 152 x 9.5", [152., 152., 9.5, 0.])],
        Shape::RectTube => &[("102 x 51 x 6.4", [102., 51., 6.4, 0.]), ("152 x 102 x 6.4", [152., 102., 6.4, 0.]), ("203 x 102 x 9.5", [203., 102., 9.5, 0.])],
        Shape::Pipe => &[("48.3 x 3.7", [48.3, 3.7, 0., 0.]), ("60.3 x 3.9", [60.3, 3.9, 0., 0.]), ("73 x 5.2", [73., 5.2, 0., 0.]), ("88.9 x 5.5", [88.9, 5.5, 0., 0.]), ("114.3 x 6", [114.3, 6., 0., 0.])],
        Shape::Angle => &[("25 x 25 x 3.2", [25., 25., 3.2, 0.]), ("38 x 38 x 4.8", [38., 38., 4.8, 0.]), ("51 x 51 x 6.4", [51., 51., 6.4, 0.]), ("64 x 64 x 6.4", [64., 64., 6.4, 0.]), ("76 x 76 x 6.4", [76., 76., 6.4, 0.]), ("102 x 102 x 9.5", [102., 102., 9.5, 0.])],
        Shape::Channel => &[
            ("C75 x 6", [76.2, 35.8, 4.32, 6.93]), ("C100 x 8", [101.6, 40.2, 4.67, 7.52]), ("C130 x 10", [127., 44.5, 4.83, 8.13]),
            ("C150 x 12", [152.4, 48.8, 5.08, 8.71]), ("C200 x 17", [203.2, 57.4, 5.59, 9.91]), ("C250 x 23", [254., 66., 6.1, 11.1]),
        ],
        Shape::Beam => &[
            ("W150 x 13", [148., 100., 4.3, 4.9]), ("W200 x 15", [200., 100., 4.3, 5.2]), ("W200 x 27", [207., 133., 5.8, 8.4]),
            ("W250 x 18", [251., 101., 4.8, 5.3]), ("W250 x 33", [258., 146., 6.1, 9.1]), ("W310 x 21", [303., 101., 5.1, 5.7]),
        ],
        Shape::FlatBar => &[("25 x 6", [25., 6., 0., 0.]), ("38 x 6", [38., 6., 0., 0.]), ("51 x 6", [51., 6., 0., 0.]), ("51 x 10", [51., 10., 0., 0.]), ("76 x 10", [76., 10., 0., 0.]), ("102 x 13", [102., 13., 0., 0.])],
        Shape::RoundBar => &[("13", [13., 0., 0., 0.]), ("16", [16., 0., 0., 0.]), ("19", [19., 0., 0., 0.]), ("25", [25., 0., 0., 0.]), ("32", [32., 0., 0., 0.]), ("38", [38., 0., 0., 0.]), ("51", [51., 0., 0., 0.])],
    })
}

/// IS: angles, ISMC channels and ISMB beams of IS 808; the rest as ISO.
#[rustfmt::skip]
fn is_table(s: Shape) -> Option<&'static [Row]> {
    Some(match s {
        Shape::Angle => &[
            ("25 x 25 x 3", [25., 25., 3., 0.]), ("30 x 30 x 3", [30., 30., 3., 0.]), ("40 x 40 x 5", [40., 40., 5., 0.]), ("50 x 50 x 5", [50., 50., 5., 0.]),
            ("65 x 65 x 6", [65., 65., 6., 0.]), ("75 x 75 x 6", [75., 75., 6., 0.]), ("90 x 90 x 8", [90., 90., 8., 0.]), ("100 x 100 x 8", [100., 100., 8., 0.]),
        ],
        Shape::Channel => &[("ISMC 75", [75., 40., 4.4, 7.3]), ("ISMC 100", [100., 50., 4.7, 7.5]), ("ISMC 125", [125., 65., 5., 8.1]), ("ISMC 150", [150., 75., 5.4, 9.]), ("ISMC 200", [200., 75., 6.1, 11.4])],
        Shape::Beam => &[("ISMB 100", [100., 75., 4., 7.2]), ("ISMB 125", [125., 75., 4.4, 7.6]), ("ISMB 150", [150., 80., 4.8, 7.6]), ("ISMB 200", [200., 100., 5.7, 10.8]), ("ISMB 250", [250., 125., 6.9, 12.5])],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_has_a_shape() {
        for s in Shape::ALL {
            for size in s.sizes() {
                let p = Profile::new(s, size);
                let a = p.area().unwrap();
                let half = p.half().unwrap();
                assert!(a > 0.0 && a < 4.0 * half.x * half.y + 1e-6, "{s:?} {size}: {a}");
            }
        }
        // A square tube 40 x 40 x 3: about 4·40·3 less the corners.
        let a = Profile::new(Shape::SquareTube, "40x40x3").area().unwrap();
        assert!((a - 432.0).abs() < 25.0, "{a}");
        assert!(Profile::new(Shape::Beam, "IPE 999").area().is_err());
        assert_eq!(Shape::parse("i beam"), Some(Shape::Beam));
        assert_eq!(Profile::new(Shape::SquareTube, "40 x 40 x 3").description(), "SHS 40 x 40 x 3");
    }

    #[test]
    fn every_standard_has_every_shape() {
        for st in Standard::ALL {
            for s in Shape::ALL {
                let sizes = s.sizes_in(st);
                assert!(sizes.len() >= 3, "{st:?} {s:?}");
                for size in sizes {
                    let p = Profile::of(st, s, size);
                    let a = p.area().unwrap();
                    let half = p.half().unwrap();
                    assert!(a > 0.0 && a < 4.0 * half.x * half.y + 1e-6, "{st:?} {s:?} {size}: {a}");
                }
            }
            assert_eq!(Standard::parse(st.label()), Some(st));
        }
        // Inch sizes are read in mm: a C3 x 4.1 is 3 in tall.
        let c = Profile::of(Standard::AnsiInch, Shape::Channel, "C3 x 4.1");
        assert!((c.half().unwrap().y - 1.5 * 25.4).abs() < 1e-9);
        assert_eq!(Profile::of(Standard::AnsiInch, Shape::SquareTube, "2 x 2 x 1/4").description(), "HSS 2 x 2 x 1/4");
        assert!(Shape::Beam.sizes_in(Standard::Din).contains(&"HEB 200"));
        assert!(Profile::of(Standard::Jis, Shape::Beam, "IPE 100").area().is_err());
        // Saved before standards: ISO.
        let p: Profile = serde_json::from_str(r#"{"shape": "Beam", "size": "IPE 100"}"#).unwrap();
        assert_eq!(p.standard, Standard::Iso);
        assert!(!serde_json::to_string(&p).unwrap().contains("standard"));
    }
}
