//! Units that values are shown and typed in. Documents are always kept in
//! millimetres, degrees and grams.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Length {
    Micrometer,
    #[default]
    Millimeter,
    Centimeter,
    Meter,
    Inch,
    Foot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Mass {
    Milligram,
    #[default]
    Gram,
    Kilogram,
    Pound,
}

impl Length {
    pub const ALL: [Length; 6] = [Length::Micrometer, Length::Millimeter, Length::Centimeter, Length::Meter, Length::Inch, Length::Foot];

    /// How many millimetres one of them is.
    pub fn mm(self) -> f64 {
        match self {
            Length::Micrometer => 0.001,
            Length::Millimeter => 1.0,
            Length::Centimeter => 10.0,
            Length::Meter => 1000.0,
            Length::Inch => 25.4,
            Length::Foot => 304.8,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Length::Micrometer => "µm",
            Length::Millimeter => "mm",
            Length::Centimeter => "cm",
            Length::Meter => "m",
            Length::Inch => "in",
            Length::Foot => "ft",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Length::Micrometer => "micrometers",
            Length::Millimeter => "millimeters",
            Length::Centimeter => "centimeters",
            Length::Meter => "meters",
            Length::Inch => "inches",
            Length::Foot => "feet",
        }
    }
}

impl Mass {
    pub const ALL: [Mass; 4] = [Mass::Milligram, Mass::Gram, Mass::Kilogram, Mass::Pound];

    pub fn grams(self) -> f64 {
        match self {
            Mass::Milligram => 0.001,
            Mass::Gram => 1.0,
            Mass::Kilogram => 1000.0,
            Mass::Pound => 453.59237,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Mass::Milligram => "mg",
            Mass::Gram => "g",
            Mass::Kilogram => "kg",
            Mass::Pound => "lb",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mass::Milligram => "milligrams",
            Mass::Gram => "grams",
            Mass::Kilogram => "kilograms",
            Mass::Pound => "pounds",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Units {
    pub length: Length,
    pub mass: Mass,
    /// Places after the point, of lengths and of angles.
    pub decimals: u8,
    pub angle_decimals: u8,
}

impl Default for Units {
    fn default() -> Self {
        Units { length: Length::Millimeter, mass: Mass::Gram, decimals: 2, angle_decimals: 2 }
    }
}

/// The systems SolidWorks has, by its names.
pub const SYSTEMS: [(&str, &str, Units); 4] = [
    ("MMGS", "millimeter, gram, second", Units { length: Length::Millimeter, mass: Mass::Gram, decimals: 2, angle_decimals: 2 }),
    ("CGS", "centimeter, gram, second", Units { length: Length::Centimeter, mass: Mass::Gram, decimals: 3, angle_decimals: 2 }),
    ("MKS", "meter, kilogram, second", Units { length: Length::Meter, mass: Mass::Kilogram, decimals: 5, angle_decimals: 2 }),
    ("IPS", "inch, pound, second", Units { length: Length::Inch, mass: Mass::Pound, decimals: 3, angle_decimals: 2 }),
];

/// Without needless zeros.
pub fn trim(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    if s == "-0" { "0".into() } else { s.to_string() }
}

impl Units {
    pub fn system(&self) -> &'static str {
        SYSTEMS.iter().find(|s| s.2.length == self.length && s.2.mass == self.mass).map_or("Custom", |s| s.0)
    }

    /// Millimetres in these units.
    pub fn from_mm(&self, mm: f64) -> f64 {
        mm / self.length.mm()
    }

    pub fn to_mm(&self, v: f64) -> f64 {
        v * self.length.mm()
    }

    /// A length, as a number.
    pub fn len(&self, mm: f64) -> String {
        trim(self.from_mm(mm), self.decimals as usize)
    }

    /// All that there is to know of it: for typing over.
    pub fn exact(&self, mm: f64) -> String {
        trim(self.from_mm(mm), 9)
    }

    fn power(&self, v: f64, n: i32) -> String {
        let v = v / self.length.mm().powi(n);
        // Small numbers have more places.
        let more = if v != 0.0 && v.abs() < 1.0 { (-v.abs().log10()).ceil() as usize + 2 } else { 0 };
        trim(v, (self.decimals as usize).max(more.min(12)))
    }

    pub fn area(&self, mm2: f64) -> String {
        format!("{} {}²", self.power(mm2, 2), self.length.symbol())
    }

    pub fn volume(&self, mm3: f64) -> String {
        format!("{} {}³", self.power(mm3, 3), self.length.symbol())
    }

    pub fn angle(&self, deg: f64) -> String {
        trim(deg, self.angle_decimals as usize)
    }

    pub fn mass(&self, grams: f64) -> String {
        let v = grams / self.mass.grams();
        let more = if v != 0.0 && v.abs() < 1.0 { (-v.abs().log10()).ceil() as usize + 2 } else { 0 };
        format!("{} {}", trim(v, 3.max(more.min(9))), self.mass.symbol())
    }

    /// A typed length in mm: calculations, and units of its own such as
    /// 1in, 3/8", 2.5cm. `eval` calculates plain numbers.
    pub fn parse(&self, text: &str, eval: impl Fn(&str) -> Option<f64>) -> Option<f64> {
        const NAMES: [(&str, f64); 10] = [("mm", 1.0), ("cm", 10.0), ("µm", 0.001), ("um", 0.001), ("in", 25.4), ("ft", 304.8), ("m", 1000.0), ("\"", 25.4), ("'", 304.8), ("″", 25.4)];
        let t: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        let (mut out, mut own, mut i) = (String::new(), false, 0);
        // Numbers with a unit become millimetres. Then so are all the others,
        // if they are alone: 1in + 2 is in document units for the 2.
        while i < t.len() {
            if !(t[i].is_ascii_digit() || t[i] == '.') {
                out.push(t[i]);
                i += 1;
                continue;
            }
            let from = i;
            while i < t.len() && (t[i].is_ascii_digit() || t[i] == '.') {
                i += 1;
            }
            let mut number: String = t[from..i].iter().collect();
            // A fraction belongs to its unit as a whole: 3/8in.
            let unit_at = |i: usize| NAMES.iter().find(|n| t[i.min(t.len())..].iter().collect::<String>().to_lowercase().starts_with(n.0));
            let mut k = i;
            if unit_at(i).is_none() && i < t.len() && t[i] == '/' {
                k += 1;
                let d = k;
                while k < t.len() && (t[k].is_ascii_digit() || t[k] == '.') {
                    k += 1;
                }
                if k > d && unit_at(k).is_some() {
                    number = t[from..k].iter().collect();
                    i = k;
                }
            }
            match unit_at(i) {
                Some((n, f)) => {
                    own = true;
                    i += n.chars().count();
                    out += &format!("({number}*{})", trim(*f / self.length.mm(), 15));
                }
                None => out += &number,
            }
        }
        let _ = own;
        Some(self.to_mm(eval(&out)?)).filter(|v| v.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shown_and_typed() {
        let [mm, _, m, inch] = SYSTEMS.map(|s| s.2);
        assert_eq!((mm.len(25.4), inch.len(25.4), m.len(25.4)), ("25.4".into(), "1".into(), "0.0254".into()));
        assert_eq!((inch.system(), inch.area(645.16), inch.volume(16387.064), inch.mass(453.59237)), ("IPS", "1 in²".into(), "1 in³".into(), "1 lb".into()));
        assert_eq!(m.volume(1000.0), "0.000001 m³");
        assert_eq!(trim(-0.0001, 2), "0");
        let eval = |s: &str| -> Option<f64> {
            // Enough of a calculator for this.
            fn go(s: &str) -> Option<f64> {
                if let Some((a, b)) = s.rsplit_once('+') { return Some(go(a)? + go(b)?) }
                if let Some((a, b)) = s.split_once('*') { return Some(go(a.trim_matches(['(', ')']))? * go(b.trim_matches(['(', ')']))?) }
                if let Some((a, b)) = s.split_once('/') { return Some(go(a)? / go(b)?) }
                s.trim_matches(['(', ')']).parse().ok()
            }
            go(s)
        };
        for (u, t, want) in [(mm, "12", 12.0), (mm, "1in", 25.4), (mm, "2.5 cm", 25.0), (inch, "2", 50.8), (inch, "10mm", 10.0), (mm, "3/8\"", 9.525), (mm, "1in+2", 27.4), (inch, "1 + 25.4mm", 50.8), (mm, "1ft", 304.8), (mm, "0.5 m", 500.0)] {
            let v = u.parse(t, eval).unwrap_or(f64::NAN);
            assert!((v - want).abs() < 1e-9, "{t}: {v}, not {want}");
        }
        assert!(mm.parse("abc", eval).is_none() && mm.parse("", eval).is_none());
        // What is shown for typing over comes back as it was.
        for v in [1.0, 12.345678, 1.0 / 3.0, 1e4] {
            assert!((inch.parse(&inch.exact(v), eval).unwrap() - v).abs() < 2e-8 * v.max(1.0));
        }
    }
}
