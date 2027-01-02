//! Equations: global variables (numbers or text) and expressions that drive
//! dimensions, with SolidWorks syntax plus text.
//!
//! * `"width" / 2 + 5`   a double-quoted name is a variable or dimension
//! * `"D1@Sketch1" * 2`  dimension reference
//! * `'PLA'`             text literal (single quotes)
//! * `'W=' & "width"`    joins text
//! * `IIF("type" = 'A', 10, 20)`
//!
//! Text variables and sketch text are templates: `Part {width}mm`, or
//! `{width:1}` for one decimal. `{{` is a literal brace.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::document::{Document, FeatureId, FeatureKind};
use crate::sketch::{Constraint, ConstraintId, Sketch};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Text(String),
}

impl Value {
    pub fn num(&self) -> Result<f64, String> {
        match self {
            Value::Num(v) if v.is_finite() => Ok(*v),
            Value::Num(_) => Err("The result is not a finite number.".into()),
            Value::Text(t) => Err(format!("'{t}' is text, but a number is needed here.")),
        }
    }

    pub fn show(&self, decimals: Option<usize>) -> String {
        match self {
            Value::Text(t) => t.clone(),
            Value::Num(v) => match decimals {
                Some(d) => format!("{:.*}", d.min(12), v),
                None => {
                    let s = format!("{v:.4}");
                    let s = s.trim_end_matches('0').trim_end_matches('.');
                    if s == "-0" { "0".into() } else { s.to_string() }
                }
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum VarKind {
    Number,
    Text,
}

/// A global variable.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GlobalVar {
    pub name: String,
    pub kind: VarKind,
    /// Expression for numbers, template for text.
    pub source: String,
    #[serde(default)]
    pub comment: String,
}

/// Dimension number `index` (the 1 in D1) of a feature.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DimKey {
    pub feature: FeatureId,
    pub index: usize,
}

/// An equation driving a dimension.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DimLink {
    pub key: DimKey,
    pub expr: String,
    #[serde(default)]
    pub comment: String,
}

/// An equation deciding whether a feature is suppressed.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SuppressLink {
    pub feature: FeatureId,
    pub expr: String,
    #[serde(default)]
    pub comment: String,
}

/// Read a result as "is suppressed": the words, or 0 for suppressed.
pub fn is_suppressed(v: &Value) -> Result<bool, String> {
    match v {
        Value::Num(n) => Ok(*n == 0.0),
        Value::Text(t) => match t.trim().to_lowercase().as_str() {
            "suppressed" => Ok(true),
            "unsuppressed" => Ok(false),
            _ => Err(format!("'{t}' must be 'suppressed' or 'unsuppressed'.")),
        },
    }
}

#[derive(Clone, Debug)]
pub struct DimInfo {
    pub key: DimKey,
    /// `D1@Sketch1`
    pub name: String,
    pub value: f64,
    /// A length in mm, rather than an angle or a number of things.
    pub length: bool,
}

// ---------------------------------------------------------------------
// Expression evaluator
// ---------------------------------------------------------------------

type Lookup<'a> = &'a mut dyn FnMut(&str) -> Result<Value, String>;

struct Parser<'a> {
    t: Vec<char>,
    i: usize,
    depth: usize,
    get: Lookup<'a>,
}

pub fn eval(src: &str, get: Lookup) -> Result<Value, String> {
    let src = src.trim();
    let src = src.strip_prefix('=').unwrap_or(src);
    let mut p = Parser { t: src.chars().collect(), i: 0, depth: 0, get };
    p.ws();
    if p.i >= p.t.len() {
        return Err("Enter a value or an equation.".into());
    }
    let v = p.compare()?;
    if p.i < p.t.len() {
        let rest: String = p.t[p.i..].iter().collect();
        return Err(format!("Unexpected: {rest}"));
    }
    Ok(v)
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.t.len() && self.t[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.t.get(self.i).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            self.ws();
            return true;
        }
        false
    }

    fn compare(&mut self) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err("The equation is nested too deeply.".into());
        }
        let a = self.concat()?;
        let next = self.t.get(self.i + 1).copied();
        let op = match (self.peek(), next) {
            (Some('<'), Some('>')) => "<>",
            (Some('<'), Some('=')) => "<=",
            (Some('>'), Some('=')) => ">=",
            (Some('<'), _) => "<",
            (Some('>'), _) => ">",
            (Some('='), _) => "=",
            _ => {
                self.depth -= 1;
                return Ok(a);
            }
        };
        self.i += op.len();
        self.ws();
        let b = self.concat()?;
        self.depth -= 1;
        let ord = match (&a, &b) {
            (Value::Text(x), Value::Text(y)) => x.cmp(y),
            (Value::Num(x), Value::Num(y)) => {
                if (x - y).abs() < 1e-9 {
                    std::cmp::Ordering::Equal
                } else {
                    x.total_cmp(y)
                }
            }
            _ => return Err("Text and a number cannot be compared.".into()),
        };
        let yes = match op {
            "<>" => ord.is_ne(),
            "<=" => ord.is_le(),
            ">=" => ord.is_ge(),
            "<" => ord.is_lt(),
            ">" => ord.is_gt(),
            _ => ord.is_eq(),
        };
        Ok(Value::Num(if yes { 1.0 } else { 0.0 }))
    }

    fn concat(&mut self) -> Result<Value, String> {
        let mut v = self.sum()?;
        while self.eat('&') {
            let r = self.sum()?;
            v = Value::Text(v.show(None) + &r.show(None));
        }
        Ok(v)
    }

    fn sum(&mut self) -> Result<Value, String> {
        let mut v = self.product()?;
        loop {
            if self.eat('+') {
                v = Value::Num(v.num()? + self.product()?.num()?);
            } else if self.eat('-') {
                v = Value::Num(v.num()? - self.product()?.num()?);
            } else {
                return Ok(v);
            }
        }
    }

    fn product(&mut self) -> Result<Value, String> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v = Value::Num(v.num()? * self.unary()?.num()?);
            } else if self.eat('/') {
                let d = self.unary()?.num()?;
                if d == 0.0 {
                    return Err("Division by zero.".into());
                }
                v = Value::Num(v.num()? / d);
            } else {
                return Ok(v);
            }
        }
    }

    fn unary(&mut self) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err("The equation is nested too deeply.".into());
        }
        let v = if self.eat('-') {
            Value::Num(-self.unary()?.num()?)
        } else if self.eat('+') {
            self.unary()?
        } else {
            let base = self.primary()?;
            if self.eat('^') { Value::Num(base.num()?.powf(self.unary()?.num()?)) } else { base }
        };
        self.depth -= 1;
        Ok(v)
    }

    fn quoted(&mut self, q: char) -> Result<String, String> {
        self.i += 1;
        let start = self.i;
        while self.peek().is_some_and(|c| c != q) {
            self.i += 1;
        }
        if self.peek().is_none() {
            return Err(format!("Missing closing {q}"));
        }
        let s: String = self.t[start..self.i].iter().collect();
        self.i += 1;
        self.ws();
        Ok(s)
    }

    fn word(&mut self) -> String {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '@') {
            self.i += 1;
        }
        self.t[start..self.i].iter().collect()
    }

    fn primary(&mut self) -> Result<Value, String> {
        match self.peek() {
            Some('(') => {
                self.eat('(');
                let v = self.compare()?;
                if !self.eat(')') {
                    return Err("Missing closing )".into());
                }
                Ok(v)
            }
            Some('"') => {
                let name = self.quoted('"')?;
                (self.get)(&name).map_err(|e| if e.starts_with("No variable") { format!("{e} For text, use single quotes: '{name}'") } else { e })
            }
            Some('\'') => self.quoted('\'').map(Value::Text),
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let start = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.i += 1;
                }
                let s: String = self.t[start..self.i].iter().collect();
                let v: f64 = s.parse().map_err(|_| format!("'{s}' is not a number."))?;
                self.ws();
                // Optional unit; lengths are in mm.
                let save = self.i;
                let k = match self.word().as_str() {
                    "" | "mm" | "deg" => 1.0,
                    "cm" => 10.0,
                    "m" => 1000.0,
                    "in" => 25.4,
                    _ => {
                        self.i = save;
                        1.0
                    }
                };
                self.ws();
                Ok(Value::Num(v * k))
            }
            Some(c) if c.is_alphabetic() || c == '_' => {
                let w = self.word();
                self.ws();
                if self.peek() != Some('(') {
                    return if w.eq_ignore_ascii_case("pi") { Ok(Value::Num(std::f64::consts::PI)) } else { (self.get)(&w) };
                }
                self.eat('(');
                let mut args = vec![];
                if self.peek() != Some(')') {
                    loop {
                        args.push(self.compare()?);
                        if !(self.eat(',') || self.eat(';')) {
                            break;
                        }
                    }
                }
                if !self.eat(')') {
                    return Err("Missing closing )".into());
                }
                call(&w, &args)
            }
            Some(c) => Err(format!("Unexpected: {c}")),
            None => Err("The equation is incomplete.".into()),
        }
    }
}

/// Functions; angles are in degrees.
fn call(name: &str, args: &[Value]) -> Result<Value, String> {
    let f = name.to_ascii_lowercase();
    let n = |i: usize| args.get(i).ok_or_else(|| format!("{name}: not enough arguments."))?.num();
    let want = match f.as_str() {
        "iif" | "if" => 3,
        "min" | "max" | "mod" => 2,
        "round" => args.len().clamp(1, 2),
        _ => 1,
    };
    if args.len() != want {
        return Err(format!("{name} needs {want} argument(s)."));
    }
    let v = match f.as_str() {
        "iif" | "if" => return Ok(if n(0)? != 0.0 { args[1].clone() } else { args[2].clone() }),
        "text" => return Ok(Value::Text(args[0].show(None))),
        "upper" => return Ok(Value::Text(args[0].show(None).to_uppercase())),
        "lower" => return Ok(Value::Text(args[0].show(None).to_lowercase())),
        "len" => args[0].show(None).chars().count() as f64,
        "sin" => n(0)?.to_radians().sin(),
        "cos" => n(0)?.to_radians().cos(),
        "tan" => n(0)?.to_radians().tan(),
        "arcsin" | "asin" => n(0)?.asin().to_degrees(),
        "arccos" | "acos" => n(0)?.acos().to_degrees(),
        "atn" | "atan" | "arctan" => n(0)?.atan().to_degrees(),
        "abs" => n(0)?.abs(),
        "sqr" | "sqrt" => n(0)?.sqrt(),
        "exp" => n(0)?.exp(),
        "log" | "ln" => n(0)?.ln(),
        "int" => n(0)?.floor(),
        "ceil" => n(0)?.ceil(),
        "sgn" => {
            let v = n(0)?;
            if v == 0.0 { 0.0 } else { v.signum() }
        }
        "min" => n(0)?.min(n(1)?),
        "max" => n(0)?.max(n(1)?),
        "mod" => n(0)?.rem_euclid(n(1)?),
        "round" => {
            let k = if args.len() == 2 { 10f64.powi(n(1)? as i32) } else { 1.0 };
            (n(0)? * k).round() / k
        }
        _ => return Err(format!("There is no function named {name}.")),
    };
    Value::Num(v).num().map(Value::Num)
}

/// Fill in the `{expression}` parts of a text.
pub fn eval_template(src: &str, get: Lookup) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = src;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
        } else if tail.starts_with('}') {
            out.push('}');
            rest = &tail[1..];
        } else {
            let end = tail.find('}').ok_or("Missing } in the text.")?;
            let body = &tail[1..end];
            let (expr, dec) = match body.rsplit_once(':') {
                Some((e, d)) if !d.trim().is_empty() && d.trim().chars().all(|c| c.is_ascii_digit()) => (e, d.trim().parse::<usize>().ok()),
                _ => (body, None),
            };
            out.push_str(&eval(expr, &mut *get)?.show(dec));
            rest = &tail[end + 1..];
        }
    }
    out.push_str(rest);
    Ok(out)
}

// ---------------------------------------------------------------------
// Dimensions
// ---------------------------------------------------------------------

/// Numbered dimensions of a sketch. Deleted ones keep their number, so
/// references stay valid.
pub fn sketch_dims(s: &Sketch) -> Vec<(usize, ConstraintId)> {
    s.constraints.iter().enumerate().filter(|(_, c)| c.kind.is_dimension()).enumerate().filter(|(_, (_, c))| !c.deleted).map(|(n, (i, _))| (n + 1, i)).collect()
}

pub fn dim_number(s: &Sketch, c: ConstraintId) -> Option<usize> {
    sketch_dims(s).into_iter().find(|d| d.1 == c).map(|d| d.0)
}

enum Slot<'a> {
    Real(&'a mut f64),
    Count(&'a mut u32),
}

#[derive(Clone, Copy, PartialEq)]
enum Rule {
    /// Above zero.
    More,
    /// Zero or above.
    Zero,
    Any,
}

/// A value of a feature that an equation can drive.
struct Number<'a> {
    /// The n of "Dn@Feature"; it never changes, whatever else is switched on.
    index: usize,
    name: &'static str,
    length: bool,
    rule: Rule,
    slot: Slot<'a>,
}

fn numbers(k: &mut FeatureKind) -> Vec<Number<'_>> {
    use Rule::*;
    let mut out: Vec<Number<'_>> = vec![];
    fn real<'a>(out: &mut Vec<Number<'a>>, index: usize, name: &'static str, length: bool, rule: Rule, v: &'a mut f64) {
        out.push(Number { index, name, length, rule, slot: Slot::Real(v) });
    }
    fn whole<'a>(out: &mut Vec<Number<'a>>, index: usize, name: &'static str, c: &'a mut u32) {
        out.push(Number { index, name, length: false, rule: More, slot: Slot::Count(c) });
    }
    match k {
        FeatureKind::Sketch { .. } | FeatureKind::Mirror { .. } | FeatureKind::Split { .. } | FeatureKind::Sweep { .. } | FeatureKind::Loft { .. } => {}
        FeatureKind::RefPlane { offset, .. } => real(&mut out, 1, "Offset", true, Zero, offset),
        FeatureKind::Extrude { params, .. } => {
            real(&mut out, 1, "Depth", true, More, &mut params.depth);
            if let Some((_, d)) = &mut params.dir2 {
                real(&mut out, 2, "Direction 2 depth", true, More, d);
            }
            if params.draft_deg != 0.0 {
                real(&mut out, 3, "Draft angle", false, More, &mut params.draft_deg);
            }
            if let Some(t) = &mut params.thin {
                real(&mut out, 4, "Wall thickness", true, More, &mut t.thickness);
            }
            if params.start_offset != 0.0 {
                real(&mut out, 5, "From offset", true, Any, &mut params.start_offset);
            }
            if params.end == crate::EndCondition::OffsetFromSurface {
                real(&mut out, 6, "Offset distance", true, Zero, &mut params.up_to_offset);
            }
        }
        FeatureKind::Extra(e) => {
            for (i, name, v) in e.all_numbers() {
                let length = !matches!(name, "Factor" | "Instances" | "Angle" | "Revolutions" | "Taper" | "Sides" | "Stagger Angle" | "Rotation" | "K-Factor" | "Position" | "Per quarter" | "Along" | "Across");
                let rule = match name {
                    "Angle" | "Rotation" | "Taper" | "Offset X" | "Offset Y" | "Height at point" => Any,
                    "Factor" | "Distance" if i < 7 => Any,
                    "Trim 1" | "Trim 2" | "Start Offset" | "End Offset" | "Margins" | "Clearance" | "K-Factor" | "Corner Hole" | "Miter Gap" | "Height" | "Position" | "Along" | "Across" | "Radius at point" => Zero,
                    _ => More,
                };
                real(&mut out, i, name, length, rule, v);
            }
        }
        FeatureKind::Helix { pitch, revolutions, start_deg, .. } => {
            real(&mut out, 1, "Pitch", true, More, pitch);
            real(&mut out, 2, "Revolutions", false, More, revolutions);
            real(&mut out, 3, "Start angle", false, Any, start_deg);
        }
        FeatureKind::Revolve { angle_deg, .. } => real(&mut out, 1, "Angle", false, More, angle_deg),
        FeatureKind::Fillet { radius, .. } => real(&mut out, 1, "Radius", true, More, radius),
        FeatureKind::Chamfer { distance, .. } => real(&mut out, 1, "Distance", true, More, distance),
        FeatureKind::Shell { thickness, .. } => real(&mut out, 1, "Thickness", true, More, thickness),
        FeatureKind::CopyBody { count, delta, angles_deg, origin, .. } => {
            let glam::DVec3 { x, y, z } = delta;
            real(&mut out, 1, "Delta X", true, Any, x);
            real(&mut out, 2, "Delta Y", true, Any, y);
            real(&mut out, 3, "Delta Z", true, Any, z);
            whole(&mut out, 4, "Copies", count);
            let glam::DVec3 { x, y, z } = angles_deg;
            real(&mut out, 5, "Angle X", false, Any, x);
            real(&mut out, 6, "Angle Y", false, Any, y);
            real(&mut out, 7, "Angle Z", false, Any, z);
            let glam::DVec3 { x, y, z } = origin;
            real(&mut out, 8, "Origin X", true, Any, x);
            real(&mut out, 9, "Origin Y", true, Any, y);
            real(&mut out, 10, "Origin Z", true, Any, z);
        }
        FeatureKind::Hole { params: p, .. } => {
            real(&mut out, 1, "Diameter", true, More, &mut p.diameter);
            real(&mut out, 2, "Depth", true, More, &mut p.depth);
            real(&mut out, 3, "C'bore diameter", true, More, &mut p.cbore_diameter);
            real(&mut out, 4, "C'bore depth", true, More, &mut p.cbore_depth);
            real(&mut out, 5, "C'sink diameter", true, More, &mut p.csk_diameter);
            real(&mut out, 6, "C'sink angle", false, More, &mut p.csk_angle_deg);
            if p.clearance != 0.0 {
                real(&mut out, 7, "Clearance", true, Any, &mut p.clearance);
            }
        }
        FeatureKind::LinearPattern { spacing, count, dir2, .. } => {
            real(&mut out, 1, "Spacing", true, More, spacing);
            whole(&mut out, 2, "Instances", count);
            if let Some((_, _, s, c)) = dir2 {
                real(&mut out, 3, "Direction 2 spacing", true, More, s);
                whole(&mut out, 4, "Direction 2 instances", c);
            }
        }
        FeatureKind::CircularPattern { angle_deg, count, .. } => {
            real(&mut out, 1, "Angle", false, More, angle_deg);
            whole(&mut out, 2, "Instances", count);
        }
    }
    out
}

impl Number<'_> {
    fn set(&mut self, v: f64) -> bool {
        match &mut self.slot {
            Slot::Count(c) if v.round() >= 1.0 && v <= 1000.0 => **c = v.round() as u32,
            Slot::Real(r) if v > 0.0 || self.rule == Rule::Any || (v == 0.0 && self.rule == Rule::Zero) => **r = v,
            _ => return false,
        }
        true
    }
}

impl FeatureKind {
    /// Where the values lie in memory that equations can drive, and their
    /// numbers: so that a field of the program knows what it edits.
    pub fn number_places(&mut self) -> Vec<(usize, usize)> {
        numbers(self).into_iter().map(|n| (match n.slot { Slot::Real(v) => v as *const f64 as usize, Slot::Count(c) => c as *const u32 as usize }, n.index)).collect()
    }

    pub fn number_name(&self, index: usize) -> Option<&'static str> {
        numbers(&mut self.clone()).into_iter().find(|n| n.index == index).map(|n| n.name)
    }

    /// False if it cannot have this value.
    pub fn set_number(&mut self, index: usize, v: f64) -> bool {
        // These are not there until they are something.
        if let (FeatureKind::Extrude { params, .. }, 5) = (&mut *self, index) {
            params.start_offset = v;
            return true;
        }
        numbers(self).into_iter().find(|n| n.index == index).is_some_and(|mut n| n.set(v))
    }
}

/// Evaluates names against a document, catching circular references.
struct Scope<'a> {
    doc: &'a Document,
    dims: Vec<DimInfo>,
    cache: HashMap<String, Result<Value, String>>,
    stack: Vec<String>,
}

impl<'a> Scope<'a> {
    fn new(doc: &'a Document) -> Self {
        Scope { doc, dims: doc.dims(), cache: HashMap::new(), stack: vec![] }
    }

    fn get(&mut self, name: &str) -> Result<Value, String> {
        let key = name.trim().to_lowercase();
        if let Some(v) = self.cache.get(&key) {
            return v.clone();
        }
        if self.stack.contains(&key) {
            return Err(format!("Circular reference through \"{}\".", name.trim()));
        }
        self.stack.push(key.clone());
        let v = self.compute(&key, name.trim());
        self.stack.pop();
        self.cache.insert(key, v.clone());
        v
    }

    fn compute(&mut self, key: &str, name: &str) -> Result<Value, String> {
        let doc = self.doc;
        if let Some(g) = doc.globals.iter().find(|g| g.name.trim().to_lowercase() == key) {
            return match g.kind {
                VarKind::Number => Ok(Value::Num(self.eval(&g.source)?.num()?)),
                VarKind::Text => self.template(&g.source).map(Value::Text),
            };
        }
        let Some((k, v)) = self.dims.iter().find(|d| d.name.to_lowercase() == key).map(|d| (d.key, d.value)) else {
            // SolidWorks writes the states in double quotes.
            if key == "suppressed" || key == "unsuppressed" {
                return Ok(Value::Text(key.to_string()));
            }
            return Err(format!("No variable or dimension is named \"{name}\"."));
        };
        match doc.link(k) {
            Some(e) => Ok(Value::Num(self.eval(e)?.num()?)),
            None => Ok(Value::Num(v)),
        }
    }

    fn eval(&mut self, src: &str) -> Result<Value, String> {
        eval(src, &mut |n: &str| self.get(n))
    }

    fn template(&mut self, src: &str) -> Result<String, String> {
        let text = eval_template(src, &mut |n: &str| self.get(n))?;
        // Custom properties: `$PRP:"Name"` or `$PRP:Name`.
        let doc = self.doc;
        Ok(crate::drawing::expand(&text, &|n| doc.prop(n)))
    }
}

impl Document {
    /// Every dimension in the part, in tree order.
    pub fn dims(&self) -> Vec<DimInfo> {
        let mut out = vec![];
        for f in &self.features {
            let mut push = |index: usize, value: f64, length: bool| out.push(DimInfo { key: DimKey { feature: f.id, index }, name: format!("D{index}@{}", f.name), value, length });
            if let FeatureKind::Sketch { sketch, .. } = &f.kind {
                for (n, c) in sketch_dims(sketch) {
                    push(n, sketch.constraints[c].kind.display_value().unwrap_or(0.0), !matches!(sketch.constraints[c].kind, Constraint::Angle { .. }));
                }
            } else {
                let mut k = f.kind.clone();
                for n in numbers(&mut k) {
                    let v = match n.slot {
                        Slot::Real(v) => *v,
                        Slot::Count(c) => *c as f64,
                    };
                    push(n.index, v, n.length);
                }
            }
        }
        out
    }

    pub fn link(&self, key: DimKey) -> Option<&str> {
        self.links.iter().find(|l| l.key == key).map(|l| l.expr.as_str())
    }

    /// Drive a dimension by an equation; an empty one removes the link.
    pub fn set_link(&mut self, key: DimKey, expr: &str) {
        let comment = self.links.iter().find(|l| l.key == key).map(|l| l.comment.clone()).unwrap_or_default();
        self.links.retain(|l| l.key != key);
        let expr = expr.trim();
        let expr = expr.strip_prefix('=').unwrap_or(expr).trim();
        if !expr.is_empty() {
            self.links.push(DimLink { key, expr: expr.to_string(), comment });
        }
    }

    pub fn eval_number(&self, src: &str) -> Result<f64, String> {
        Scope::new(self).eval(src)?.num()
    }

    pub fn eval_value(&self, src: &str) -> Result<Value, String> {
        Scope::new(self).eval(src)
    }

    /// Set or clear (empty) the suppression equation of a feature.
    pub fn set_suppress_link(&mut self, feature: FeatureId, expr: &str) {
        let comment = self.suppress.iter().find(|l| l.feature == feature).map(|l| l.comment.clone()).unwrap_or_default();
        self.suppress.retain(|l| l.feature != feature);
        let expr = expr.trim();
        let expr = expr.strip_prefix('=').unwrap_or(expr).trim();
        if !expr.is_empty() {
            self.suppress.push(SuppressLink { feature, expr: expr.to_string(), comment });
        }
    }

    /// Equations as text, one per line, like SolidWorks' export.
    pub fn export_equations(&self) -> String {
        let mut out = String::new();
        let mut line = |name: &str, value: &str, comment: &str| {
            out.push_str(&format!("\"{}\"= {}", name.trim(), value.replace(['\r', '\n'], " ")));
            if !comment.trim().is_empty() {
                out.push_str(&format!("\t// {}", comment.trim().replace(['\r', '\n'], " ")));
            }
            out.push('\n');
        };
        for g in &self.globals {
            match g.kind {
                VarKind::Number => line(&g.name, g.source.trim().trim_start_matches('=').trim(), &g.comment),
                // Text templates are written in single quotes.
                VarKind::Text => line(&g.name, &format!("'{}'", g.source), &g.comment),
            }
        }
        for l in &self.suppress {
            if let Some(f) = self.get(l.feature) {
                line(&f.name, l.expr.trim(), &l.comment);
            }
        }
        for d in self.dims() {
            if let Some(l) = self.links.iter().find(|l| l.key == d.key) {
                line(&d.name, l.expr.trim().trim_start_matches('=').trim(), &l.comment);
            }
        }
        out
    }

    /// Read equations written by [`Document::export_equations`]. Returns how
    /// many were taken, and the lines that could not be used.
    pub fn import_equations(&mut self, text: &str) -> (usize, Vec<String>) {
        let mut taken = 0;
        let mut bad = vec![];
        let dims = self.dims();
        for raw in text.trim_start_matches('\u{feff}').lines() {
            let raw = raw.trim();
            if raw.is_empty() || raw.starts_with("//") {
                continue;
            }
            let (body, comment) = match raw.split_once("\t//") {
                Some((b, c)) => (b.trim(), c.trim().to_string()),
                None => (raw, String::new()),
            };
            let parsed = body.strip_prefix('"').and_then(|b| b.split_once('"')).and_then(|(name, rest)| rest.trim_start().strip_prefix('=').map(|v| (name.trim().to_string(), v.trim().to_string())));
            let Some((name, value)) = parsed.filter(|p| !p.0.is_empty() && !p.1.is_empty()) else {
                bad.push(raw.to_string());
                continue;
            };
            let same = |n: &str| n.trim().to_lowercase() == name.to_lowercase();
            let global = self.globals.iter().position(|g| same(&g.name));
            if global.is_none() && name.contains('@') {
                match dims.iter().find(|d| same(&d.name)) {
                    Some(d) => {
                        self.set_link(d.key, &value);
                        if let Some(l) = self.links.iter_mut().find(|l| l.key == d.key) {
                            l.comment = comment;
                        }
                        taken += 1;
                    }
                    None => bad.push(raw.to_string()),
                }
                continue;
            }
            let feature = self.features.iter().find(|f| same(&f.name)).map(|f| f.id);
            if let (None, Some(id)) = (global, feature) {
                self.set_suppress_link(id, &value);
                if let Some(l) = self.suppress.iter_mut().find(|l| l.feature == id) {
                    l.comment = comment;
                }
                taken += 1;
                continue;
            }
            // A number can never be one quoted text, so this is unambiguous.
            let quoted = value.len() >= 2 && value.starts_with('\'') && value.ends_with('\'');
            let (kind, source) = if quoted { (VarKind::Text, value[1..value.len() - 1].to_string()) } else { (VarKind::Number, value) };
            let g = GlobalVar { name, kind, source, comment };
            match global {
                Some(i) => self.globals[i] = g,
                None => self.globals.push(g),
            }
            taken += 1;
        }
        (taken, bad)
    }

    pub fn eval_text(&self, src: &str) -> Result<String, String> {
        Scope::new(self).template(src)
    }

    pub fn eval_var(&self, name: &str) -> Result<Value, String> {
        Scope::new(self).get(name)
    }

    /// A copy with these dimensions at these values, for one instance of a
    /// Variable Pattern: sketches solved again, equations left as they are.
    pub fn varied(&self, values: &[(DimKey, f64)]) -> Result<Document, String> {
        let mut doc = self.clone();
        let dims = self.dims();
        for f in &mut doc.features {
            let mine: Vec<(usize, f64)> = values.iter().filter(|(k, _)| k.feature == f.id).map(|(k, v)| (k.index, *v)).collect();
            if mine.is_empty() {
                continue;
            }
            let name = |i: usize| dims.iter().find(|d| d.key == DimKey { feature: f.id, index: i }).map_or_else(|| format!("D{i}@{}", f.name), |d| d.name.clone());
            match &mut f.kind {
                FeatureKind::Sketch { sketch, .. } => {
                    let numbered = sketch_dims(sketch);
                    for (i, v) in &mine {
                        let Some((_, c)) = numbered.iter().find(|x| x.0 == *i).copied() else { return Err(format!("\"{}\" no longer exists.", name(*i))) };
                        let angle = matches!(sketch.constraints[c].kind, Constraint::Angle { .. });
                        if *v <= 0.0 || (angle && *v >= 180.0) {
                            return Err(format!("\"{}\" cannot be {}.", name(*i), Value::Num(*v).show(None)));
                        }
                        sketch.constraints[c].kind.set_display_value(*v);
                    }
                    sketch.solve();
                    if sketch.state() == crate::sketch::DefinitionState::OverDefined {
                        return Err(format!("{} cannot be solved with the values of an instance.", f.name));
                    }
                }
                kind => {
                    for (i, v) in &mine {
                        if !kind.set_number(*i, *v) {
                            return Err(format!("\"{}\" cannot be {}.", name(*i), Value::Num(*v).show(None)));
                        }
                    }
                }
            }
        }
        Ok(doc)
    }

    /// Give a dimension a plain value, dropping its equation.
    pub fn set_dim(&mut self, key: DimKey, value: f64) -> Vec<String> {
        self.set_link(key, &format!("{value:.9}"));
        let errors = self.apply_equations();
        self.set_link(key, "");
        errors
    }

    /// Rename a global variable and everything that uses it.
    pub fn rename_variable(&mut self, index: usize, new: &str) {
        let Some(g) = self.globals.get_mut(index) else { return };
        let old = std::mem::replace(&mut g.name, new.to_string());
        if old.trim().is_empty() || new.trim().is_empty() {
            return;
        }
        let (old, new) = (old.trim().to_string(), new.trim());
        let fix = |s: &mut String| *s = s.replace(&format!("\"{old}\""), &format!("\"{new}\"")).replace(&format!("{{{old}}}"), &format!("{{{new}}}")).replace(&format!("{{{old}:"), &format!("{{{new}:"));
        self.globals.iter_mut().for_each(|g| fix(&mut g.source));
        self.links.iter_mut().for_each(|l| fix(&mut l.expr));
        self.suppress.iter_mut().for_each(|l| fix(&mut l.expr));
        for f in &mut self.features {
            if let FeatureKind::Sketch { sketch, .. } = &mut f.kind {
                sketch.texts.iter_mut().for_each(|t| fix(&mut t.text));
            }
        }
    }

    /// Rename a feature and every equation that mentions it.
    pub fn rename_feature(&mut self, id: FeatureId, new: &str) {
        let Some(f) = self.get_mut(id) else { return };
        let old = std::mem::replace(&mut f.name, new.to_string());
        // (A port has the name of its Connection Point, or that and a number.)
        for p in self.ports.iter_mut().filter(|p| p.from == Some(id)) {
            p.name = p.name.strip_prefix(old.as_str()).map(|more| format!("{new}{more}")).unwrap_or(std::mem::take(&mut p.name));
        }
        let fix = |s: &mut String| *s = replace_feature_name(s, &old, new);
        self.suppress.iter_mut().for_each(|l| fix(&mut l.expr));
        self.globals.iter_mut().for_each(|g| fix(&mut g.source));
        self.links.iter_mut().for_each(|l| fix(&mut l.expr));
        for f in &mut self.features {
            if let FeatureKind::Sketch { sketch, .. } = &mut f.kind {
                sketch.texts.iter_mut().for_each(|t| fix(&mut t.text));
            }
        }
    }

    /// Evaluate all equations and write the results into dimensions and
    /// sketch texts. Returns the problems found.
    pub fn apply_equations(&mut self) -> Vec<String> {
        let dims = self.dims();
        // Links of deleted features go away. A dimension that is merely
        // absent right now (Direction 2 switched off) keeps its equation.
        let alive: Vec<FeatureId> = self.features.iter().map(|f| f.id).collect();
        self.links.retain(|l| alive.contains(&l.key.feature));
        self.suppress.retain(|l| alive.contains(&l.feature));
        let mut states: Vec<(FeatureId, bool)> = vec![];

        let mut errors = vec![];
        let mut values: Vec<(DimInfo, f64)> = vec![];
        let mut texts: Vec<(FeatureId, usize, String)> = vec![];
        {
            let doc: &Document = self;
            let mut scope = Scope::new(doc);
            for (i, g) in doc.globals.iter().enumerate() {
                let name = g.name.trim().to_lowercase();
                if name.is_empty() {
                    errors.push("A global variable has no name.".to_string());
                } else if doc.globals[..i].iter().any(|o| o.name.trim().to_lowercase() == name) {
                    errors.push(format!("\"{}\" is defined twice.", g.name.trim()));
                } else if let Err(e) = scope.get(&g.name) {
                    errors.push(format!("\"{}\": {e}", g.name.trim()));
                }
            }
            for l in &doc.suppress {
                match scope.eval(&l.expr).and_then(|v| is_suppressed(&v)) {
                    Ok(s) => states.push((l.feature, s)),
                    Err(e) => errors.push(format!("\"{}\": {e}", doc.get(l.feature).map_or("", |f| f.name.as_str()))),
                }
            }
            for d in dims.iter().filter(|d| doc.link(d.key).is_some()) {
                match scope.get(&d.name).and_then(|v| v.num()) {
                    Ok(v) => values.push((d.clone(), v)),
                    Err(e) => errors.push(format!("\"{}\": {e}", d.name)),
                }
            }
            for f in &doc.features {
                let FeatureKind::Sketch { sketch, .. } = &f.kind else { continue };
                for (i, t) in sketch.live_texts() {
                    match scope.template(&t.text) {
                        Ok(s) if s != t.resolved => texts.push((f.id, i, s)),
                        Ok(_) => {}
                        Err(e) => errors.push(format!("Text in {}: {e}", f.name)),
                    }
                }
            }
        }
        for (id, s) in states {
            if let Some(f) = self.get_mut(id) {
                f.suppressed = s;
            }
        }
        for (id, i, s) in texts {
            if let Some(sk) = self.sketch_mut(id) {
                sk.texts[i].resolved = s;
            }
        }
        for f in &mut self.features {
            let mine: Vec<&(DimInfo, f64)> = values.iter().filter(|(d, v)| d.key.feature == f.id && (d.value - v).abs() > 1e-9).collect();
            if mine.is_empty() {
                continue;
            }
            match &mut f.kind {
                FeatureKind::Sketch { sketch, .. } => {
                    let before = sketch.clone();
                    let numbered = sketch_dims(sketch);
                    for (d, v) in mine {
                        let Some((_, c)) = numbered.iter().find(|x| x.0 == d.key.index).copied() else { continue };
                        let angle = matches!(sketch.constraints[c].kind, Constraint::Angle { .. });
                        if *v <= 0.0 || (angle && *v >= 180.0) {
                            errors.push(format!("\"{}\" cannot be {}.", d.name, Value::Num(*v).show(None)));
                            continue;
                        }
                        sketch.constraints[c].kind.set_display_value(*v);
                    }
                    sketch.solve();
                    if sketch.state() == crate::sketch::DefinitionState::OverDefined && before.state() != crate::sketch::DefinitionState::OverDefined {
                        *sketch = before;
                        errors.push(format!("{} cannot be solved with the values from its equations.", f.name));
                    }
                }
                kind => {
                    let mut all = numbers(kind);
                    for (d, v) in mine {
                        if let Some(n) = all.iter_mut().find(|n| n.index == d.key.index) {
                            if !n.set(*v) {
                                errors.push(format!("\"{}\" cannot be {}.", d.name, Value::Num(*v).show(None)));
                            }
                        }
                    }
                }
            }
        }
        errors
    }
}

impl Document {
    /// The feature an equation error is about (its dimension, its
    /// suppression, its text, or its sketch), if it is about one.
    pub fn equation_error_feature(&self, error: &str) -> Option<FeatureId> {
        self.features
            .iter()
            .filter(|f| {
                let n = f.name.as_str();
                error.contains(&format!("@{n}\"")) || error.starts_with(&format!("\"{n}\":")) || error.starts_with(&format!("{n} cannot")) || error.starts_with(&format!("Text in {n}:"))
            })
            // The longest name: Sketch10 rather than Sketch1.
            .max_by_key(|f| f.name.len())
            .map(|f| f.id)
    }
}

fn replace_feature_name(s: &str, old: &str, new: &str) -> String {
    let pat = format!("@{old}");
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(&pat) {
        let after = &rest[i + pat.len()..];
        let whole = !after.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
        out.push_str(&rest[..i]);
        out.push('@');
        out.push_str(if whole { new } else { old });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod error_place_tests {
    use super::*;
    use crate::document::{PlaneRef, StdPlane};

    #[test]
    fn equation_errors_name_their_feature() {
        let mut doc = Document::default();
        for n in ["Sketch1", "Sketch10", "Boss-Extrude1"] {
            let id = doc.add_feature(FeatureKind::Sketch { sketch: Default::default(), plane: PlaneRef::Std(StdPlane::Front) });
            doc.features.iter_mut().find(|f| f.id == id).unwrap().name = n.into();
        }
        let id = |n: &str| doc.features.iter().find(|f| f.name == n).map(|f| f.id);
        assert_eq!(doc.equation_error_feature("\"D1@Sketch10\": unknown \"x\""), id("Sketch10"));
        assert_eq!(doc.equation_error_feature("Sketch1 cannot be solved with the values from its equations."), id("Sketch1"));
        assert_eq!(doc.equation_error_feature("\"D2@Boss-Extrude1\" cannot be -3."), id("Boss-Extrude1"));
        assert_eq!(doc.equation_error_feature("\"width\": unknown \"y\""), None);
    }

    #[test]
    fn sketch_text_reads_custom_properties() {
        let mut doc = Document::default();
        let mut sk = crate::sketch::Sketch::new();
        let p = sk.add_point(glam::DVec2::ZERO);
        let anchor = sk.add_entity(crate::sketch::EntityKind::Point { p }, true);
        let mut t = crate::text::SketchText::new(anchor);
        t.text = "$PRP:Owner / $PRP:\"Part No\" / $PRP:Missing".into();
        sk.texts.push(t);
        let id = doc.add_feature(FeatureKind::Sketch { sketch: sk, plane: PlaneRef::Std(StdPlane::Front) });
        doc.set_prop("Owner", "Rommel");
        doc.set_prop("Part No", "CP-02");
        assert!(doc.apply_equations().is_empty());
        assert_eq!(doc.sketch(id).unwrap().texts[0].resolved, "Rommel / CP-02 / $PRP:Missing");
        // A changed property shows at the next rebuild.
        doc.set_prop("Owner", "Mendy");
        doc.apply_equations();
        assert_eq!(doc.sketch(id).unwrap().texts[0].resolved, "Mendy / CP-02 / $PRP:Missing");
    }
}
