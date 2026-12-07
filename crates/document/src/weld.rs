//! Weldments, as in SolidWorks: the profiles of structural members (tubes,
//! pipes, angles, channels, beams and bars), their sizes, and their shapes.
//!
//! Sizes are ISO metric: square and rectangular hollow sections (EN 10219),
//! pipes (EN 10220), equal angles (EN 10056), UPN channels and IPE beams
//! (EN 10365), flat and round bars.

use glam::DVec2;
use serde::{Deserialize, Serialize};

use crate::profile::{Region, Seg};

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

    /// The sizes there are, by name.
    pub fn sizes(self) -> Vec<&'static str> {
        table(self).iter().map(|s| s.0).collect()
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
fn table(s: Shape) -> &'static [(&'static str, [f64; 4])] {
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

/// A profile of a given size.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub shape: Shape,
    pub size: String,
}

impl Profile {
    pub fn new(shape: Shape, size: &str) -> Profile {
        Profile { shape, size: size.into() }
    }

    fn numbers(&self) -> Result<[f64; 4], String> {
        let want = self.size.trim().to_lowercase().replace(['×', '*'], "x").split_whitespace().collect::<Vec<_>>().join(" ");
        table(self.shape)
            .iter()
            .find(|s| s.0.to_lowercase() == want || s.0.to_lowercase().replace(' ', "") == want.replace(' ', ""))
            .map(|s| s.1)
            .ok_or_else(|| format!("There is no {} {}. Sizes: {}.", self.shape.label(), self.size, self.shape.sizes().join(", ")))
    }

    /// "SHS 40 x 40 x 3".
    pub fn description(&self) -> String {
        match self.shape {
            Shape::Channel | Shape::Beam => self.size.clone(),
            Shape::Pipe => format!("PIPE {}", self.size),
            s => format!("{} {}", s.short(), self.size),
        }
    }

    /// Half the width and height of the box around it.
    pub fn half(&self) -> Result<DVec2, String> {
        let n = self.numbers()?;
        Ok(match self.shape {
            Shape::Pipe | Shape::RoundBar => DVec2::splat(n[0] / 2.0),
            Shape::Channel | Shape::Beam => DVec2::new(n[1] / 2.0, n[0] / 2.0),
            _ => DVec2::new(n[0] / 2.0, n[1] / 2.0),
        })
    }

    /// The shape, centered on the middle of the box around it, its height
    /// along y.
    pub fn region(&self) -> Result<Region, String> {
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

fn polygon(p: &[DVec2]) -> Vec<Seg> {
    (0..p.len()).map(|i| Seg::Line(p[i], p[(i + 1) % p.len()])).collect()
}

fn reversed(l: Vec<Seg>) -> Vec<Seg> {
    l.into_iter()
        .rev()
        .map(|s| match s {
            Seg::Line(a, b) => Seg::Line(b, a),
            Seg::Arc { start, mid, end, center } => Seg::Arc { start: end, mid, end: start, center },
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
}
