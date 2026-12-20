//! Solids and surfaces to STEP files (ISO 10303-21, AP214) and back.

/// Bodies of files made with OpenCASCADE.
pub(crate) mod older;

use crate::api::{Color, Error, Solid};
use crate::curve::Curve;
use crate::make::{Piece, Res, moved_surface, turned_surface};
use crate::math::*;
use crate::nurbs::{Sheet, Spline};
use crate::sheets;
use crate::surf::Surf;
use crate::topo::*;
use glam::{DMat3, DVec2, DVec3};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

// ---------- out ----------

#[derive(Default)]
struct Out {
    text: String,
    n: usize,
    points: HashMap<[u64; 3], usize>,
    ways: HashMap<[u64; 3], usize>,
    vs: HashMap<*const Vert, usize>,
    es: HashMap<*const Edg, usize>,
    paints: HashMap<[u32; 3], usize>,
}

fn num(x: f64) -> String {
    let mut s = format!("{:?}", if x == 0.0 { 0.0 } else { x });
    if let Some(i) = s.find('e') {
        // 1e-7 is 1.E-7 here.
        let m = if s[..i].contains('.') { s[..i].to_string() } else { format!("{}.", &s[..i]) };
        return format!("{m}E{}", &s[i + 1..]);
    }
    if s.ends_with(".0") {
        s.pop();
    }
    s
}

fn refs(v: &[usize]) -> String {
    v.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")
}

fn nums(v: &[f64]) -> String {
    v.iter().map(|x| num(*x)).collect::<Vec<_>>().join(",")
}

/// Each knot once, and how often it is there.
fn knots(k: &[f64]) -> (Vec<f64>, Vec<usize>) {
    let (mut v, mut m): (Vec<f64>, Vec<usize>) = (vec![], vec![]);
    for x in k {
        if v.last().is_some_and(|y| (x - y).abs() < 1e-12 * (1.0 + x.abs())) {
            *m.last_mut().unwrap() += 1;
        } else {
            v.push(*x);
            m.push(1);
        }
    }
    (v, m)
}

fn list(v: &[usize]) -> String {
    v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
}

impl Out {
    fn put(&mut self, s: impl std::fmt::Display) -> usize {
        self.n += 1;
        let _ = writeln!(self.text, "#{}={s};", self.n);
        self.n
    }
    fn point(&mut self, p: DVec3) -> usize {
        let k = p.to_array().map(|x| (x + 0.0).to_bits());
        if let Some(i) = self.points.get(&k) {
            return *i;
        }
        let i = self.put(format!("CARTESIAN_POINT('',({}))", nums(&p.to_array())));
        self.points.insert(k, i);
        i
    }
    fn way(&mut self, d: DVec3) -> usize {
        let k = d.to_array().map(|x| (x + 0.0).to_bits());
        if let Some(i) = self.ways.get(&k) {
            return *i;
        }
        let i = self.put(format!("DIRECTION('',({}))", nums(&d.to_array())));
        self.ways.insert(k, i);
        i
    }
    fn frame(&mut self, f: &Frame) -> usize {
        let (o, z, x) = (self.point(f.o), self.way(f.z), self.way(f.x));
        self.put(format!("AXIS2_PLACEMENT_3D('',#{o},#{z},#{x})"))
    }
    fn vertex(&mut self, v: &V) -> usize {
        if let Some(i) = self.vs.get(&Arc::as_ptr(v)) {
            return *i;
        }
        let p = self.point(v.p);
        let i = self.put(format!("VERTEX_POINT('',#{p})"));
        self.vs.insert(Arc::as_ptr(v), i);
        i
    }
    fn curve(&mut self, e: &Edg) -> usize {
        match &e.c {
            Curve::Line { o, d } => {
                let (p, d) = (self.point(*o), self.way(*d));
                let v = self.put(format!("VECTOR('',#{d},1.)"));
                self.put(format!("LINE('',#{p},#{v})"))
            }
            Curve::Circle { f, r } => {
                let f = self.frame(f);
                self.put(format!("CIRCLE('',#{f},{})", num(*r)))
            }
            Curve::Ellipse { f, a, b } => {
                // Its longer half is the first.
                let (g, a, b) = if a >= b { (*f, *a, *b) } else { (Frame { o: f.o, x: f.y, y: -f.x, z: f.z }, *b, *a) };
                let g = self.frame(&g);
                self.put(format!("ELLIPSE('',#{g},{},{})", num(a), num(b)))
            }
            c => {
                let s = c.spline(e.a, e.b);
                let p: Vec<usize> = s.cps.iter().map(|p| self.point(*p)).collect();
                let (k, m) = knots(&s.knots);
                let closed = if e.closed() { ".T." } else { ".F." };
                if s.w.is_empty() {
                    self.put(format!("B_SPLINE_CURVE_WITH_KNOTS('',{},({}),.UNSPECIFIED.,{closed},.F.,({}),({}),.UNSPECIFIED.)", s.deg, refs(&p), list(&m), nums(&k)))
                } else {
                    self.put(format!(
                        "(BOUNDED_CURVE()B_SPLINE_CURVE({},({}),.UNSPECIFIED.,{closed},.F.)B_SPLINE_CURVE_WITH_KNOTS(({}),({}),.UNSPECIFIED.)CURVE()GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE(({}))REPRESENTATION_ITEM(''))",
                        s.deg, refs(&p), list(&m), nums(&k), nums(&s.w)
                    ))
                }
            }
        }
    }
    fn edge(&mut self, e: &E) -> usize {
        if let Some(i) = self.es.get(&Arc::as_ptr(e)) {
            return *i;
        }
        let (a, b, c) = (self.vertex(&e.v[0]), self.vertex(&e.v[1]), self.curve(e));
        let i = self.put(format!("EDGE_CURVE('',#{a},#{b},#{c},.T.)"));
        self.es.insert(Arc::as_ptr(e), i);
        i
    }
    fn surface(&mut self, s: &Surf) -> usize {
        // A cone opens along its axis.
        let turned = |f: &Frame| Frame { o: f.o, x: f.x, y: -f.y, z: -f.z };
        match s {
            Surf::Plane { f } => {
                let f = self.frame(f);
                self.put(format!("PLANE('',#{f})"))
            }
            Surf::Cylinder { f, r } => {
                let f = self.frame(f);
                self.put(format!("CYLINDRICAL_SURFACE('',#{f},{})", num(*r)))
            }
            Surf::Cone { f, r, k } => {
                let g = if *k < 0.0 { turned(f) } else { *f };
                let k = k.abs();
                // Its radius is given where it has one.
                let (g, r) = if *r < 0.0 { (Frame { o: g.o + g.z * ((1.0 - r) / k), ..g }, 1.0) } else { (g, *r) };
                let f = self.frame(&g);
                self.put(format!("CONICAL_SURFACE('',#{f},{},{})", num(r), num(k.atan())))
            }
            Surf::Sphere { f, r } => {
                let f = self.frame(f);
                self.put(format!("SPHERICAL_SURFACE('',#{f},{})", num(*r)))
            }
            Surf::Torus { f, r, t } => {
                let f = self.frame(f);
                if s.waist().is_some() {
                    return self.put(format!("DEGENERATE_TOROIDAL_SURFACE('',#{f},{},{},.T.)", num(*r), num(*t)));
                }
                self.put(format!("TOROIDAL_SURFACE('',#{f},{},{})", num(*r), num(*t)))
            }
            Surf::Sheet(s) => {
                let p: Vec<usize> = s.cps.iter().map(|p| self.point(*p)).collect();
                let rows: Vec<String> = p.chunks(s.nv).map(|r| format!("({})", refs(r))).collect();
                let ((ku, mu), (kv, mv)) = (knots(&s.ku), knots(&s.kv));
                let yes = |x: bool| if x { ".T." } else { ".F." };
                let head = format!("{},{},({}),.UNSPECIFIED.,{},{},.F.", s.du, s.dv, rows.join(","), yes(s.closed_u), yes(s.closed_v));
                let tail = format!("({}),({}),({}),({}),.UNSPECIFIED.", list(&mu), list(&mv), nums(&ku), nums(&kv));
                if s.w.is_empty() {
                    self.put(format!("B_SPLINE_SURFACE_WITH_KNOTS('',{head},{tail})"))
                } else {
                    let w: Vec<String> = s.w.chunks(s.nv).map(|r| format!("({})", nums(r))).collect();
                    self.put(format!("(BOUNDED_SURFACE()B_SPLINE_SURFACE({head})B_SPLINE_SURFACE_WITH_KNOTS({tail})GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_SURFACE(({}))REPRESENTATION_ITEM('')SURFACE())", w.join(",")))
                }
            }
        }
    }
    fn face(&mut self, f: &F) -> usize {
        let t = f.trim();
        let sign = if f.flip { -1.0 } else { 1.0 };
        // The loop that goes round the others, if one does.
        let outer = (0..f.loops.len()).filter(|i| t.rounds[*i].wind == DVec2::ZERO).max_by(|a, b| (t.rounds[*a].area() * sign).total_cmp(&(t.rounds[*b].area() * sign))).filter(|_| t.rounds.iter().all(|r| r.wind == DVec2::ZERO));
        let mut bounds = vec![];
        for (i, l) in f.loops.iter().enumerate() {
            let o: Vec<usize> = l.iter().map(|c| { let e = self.edge(&c.e); self.put(format!("ORIENTED_EDGE('',*,*,#{e},{})", if c.fwd { ".T." } else { ".F." })) }).collect();
            let l = self.put(format!("EDGE_LOOP('',({}))", refs(&o)));
            bounds.push(self.put(format!("{}('',#{l},.T.)", if outer == Some(i) { "FACE_OUTER_BOUND" } else { "FACE_BOUND" })));
        }
        if bounds.is_empty() {
            // A whole sphere or ring is bounded by a point of it.
            let p = match &f.s {
                Surf::Sphere { f, r } => f.o - f.z * *r,
                s => s.p(0.0, 0.0),
            };
            let p = self.point(p);
            let v = self.put(format!("VERTEX_POINT('',#{p})"));
            let l = self.put(format!("VERTEX_LOOP('',#{v})"));
            bounds.push(self.put(format!("FACE_BOUND('',#{l},.T.)")));
        }
        let s = self.surface(&f.s);
        self.put(format!("ADVANCED_FACE('',({}),#{s},{})", refs(&bounds), if f.flip { ".F." } else { ".T." }))
    }
    fn painted(&mut self, item: usize, c: &Color) -> usize {
        let k = [c.r, c.g, c.b].map(f32::to_bits);
        let p = match self.paints.get(&k) {
            Some(p) => *p,
            None => {
                let c = self.put(format!("COLOUR_RGB('',{},{},{})", num(c.r as f64), num(c.g as f64), num(c.b as f64)));
                let c = self.put(format!("FILL_AREA_STYLE_COLOUR('',#{c})"));
                let c = self.put(format!("FILL_AREA_STYLE('',(#{c}))"));
                let c = self.put(format!("SURFACE_STYLE_FILL_AREA(#{c})"));
                let c = self.put(format!("SURFACE_SIDE_STYLE('',(#{c}))"));
                let c = self.put(format!("SURFACE_STYLE_USAGE(.BOTH.,#{c})"));
                let c = self.put(format!("PRESENTATION_STYLE_ASSIGNMENT((#{c}))"));
                self.paints.insert(k, c);
                c
            }
        };
        self.put(format!("STYLED_ITEM('color',(#{p}),#{item})"))
    }
}

pub fn write(solids: &[&Solid]) -> String {
    let mut o = Out::default();
    let app = o.put("APPLICATION_CONTEXT('core data for automotive mechanical design processes')");
    o.put(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{app})"));
    let pc = o.put(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let p = o.put(format!("PRODUCT('Part','Part','',(#{pc}))"));
    o.put(format!("PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{p}))"));
    let pf = o.put(format!("PRODUCT_DEFINITION_FORMATION('','',#{p})"));
    let dc = o.put(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"));
    let pd = o.put(format!("PRODUCT_DEFINITION('design','',#{pf},#{dc})"));
    let ps = o.put(format!("PRODUCT_DEFINITION_SHAPE('','',#{pd})"));
    let (l, a, s) = (o.put("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))"), o.put("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))"), o.put("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())"));
    let un = o.put(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-5),#{l},'distance_accuracy_value','confusion accuracy')"));
    let cx = o.put(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{un}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{l},#{a},#{s}))REPRESENTATION_CONTEXT('',''))"));
    let (mut whole, mut open, mut styled) = (vec![], vec![], vec![]);
    for s in solids {
        let b = s.body();
        if b.faces.is_empty() {
            continue;
        }
        let face: HashMap<u64, usize> = b.faces.iter().map(|f| (f.id, o.face(f))).collect();
        let shells: Vec<Vec<usize>> = b.shells();
        let of = |s: &[usize]| refs(&s.iter().map(|i| face[&b.faces[*i].id]).collect::<Vec<_>>());
        let item = if b.closed() {
            let vol: Vec<f64> = shells.iter().map(|s| Body::new(s.iter().map(|i| b.faces[*i].clone()).collect()).volume()).collect();
            let solid: Vec<usize> = (0..shells.len()).filter(|i| vol[*i] > 0.0).collect();
            if shells.len() == 1 || solid.len() != 1 {
                // (Solids that are only held together have a shell each.)
                let mut last = 0;
                for (i, l) in shells.iter().enumerate() {
                    let c = o.put(format!("CLOSED_SHELL('',({}))", of(l)));
                    last = o.put(format!("MANIFOLD_SOLID_BREP('',#{c})"));
                    whole.push(last);
                    if let (true, Some(c)) = (i + 1 < shells.len(), s.colormap().get(&s.id())) {
                        styled.push(o.painted(last, c));
                    }
                }
                last
            } else {
                let outer = o.put(format!("CLOSED_SHELL('',({}))", of(&shells[solid[0]])));
                let voids: Vec<usize> = (0..shells.len()).filter(|i| *i != solid[0]).map(|i| { let c = o.put(format!("CLOSED_SHELL('',({}))", of(&shells[i]))); o.put(format!("ORIENTED_CLOSED_SHELL('',*,#{c},.T.)")) }).collect();
                let b = o.put(format!("BREP_WITH_VOIDS('',#{outer},({}))", refs(&voids)));
                whole.push(b);
                b
            }
        } else {
            let v: Vec<usize> = shells.iter().map(|s| o.put(format!("OPEN_SHELL('',({}))", of(s)))).collect();
            let m = o.put(format!("SHELL_BASED_SURFACE_MODEL('',({}))", refs(&v)));
            open.push(m);
            m
        };
        let colors = s.colormap();
        if let Some(c) = colors.get(&s.id()) {
            styled.push(o.painted(item, c));
        }
        for f in &b.faces {
            if let Some(c) = colors.get(&f.id) {
                styled.push(o.painted(face[&f.id], c));
            }
        }
    }
    let at = o.frame(&Frame::WORLD);
    for (v, kind) in [(whole, "ADVANCED_BREP_SHAPE_REPRESENTATION"), (open, "MANIFOLD_SURFACE_SHAPE_REPRESENTATION")] {
        if !v.is_empty() {
            let r = o.put(format!("{kind}('',(#{at},{}),#{cx})", refs(&v)));
            o.put(format!("SHAPE_DEFINITION_REPRESENTATION(#{ps},#{r})"));
        }
    }
    if !styled.is_empty() {
        o.put(format!("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({}),#{cx})", refs(&styled)));
    }
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('part.step','',(''),(''),'Mendy CAD','Mendy CAD','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        o.text
    )
}

// ---------- in ----------

#[derive(Clone, Debug, PartialEq)]
enum Val {
    Ref(u64),
    Num(f64),
    Str(String),
    Word(String),
    List(Vec<Val>),
    Typed(String, Vec<Val>),
    None,
}

impl Val {
    fn id(&self) -> Option<u64> {
        if let Val::Ref(i) = self { Some(*i) } else { None }
    }
    fn num(&self) -> Option<f64> {
        match self {
            Val::Num(x) => Some(*x),
            Val::Typed(_, v) => v.first()?.num(),
            _ => None,
        }
    }
    fn list(&self) -> &[Val] {
        match self {
            Val::List(v) => v,
            _ => &[],
        }
    }
    fn yes(&self) -> bool {
        matches!(self, Val::Word(w) if w == "T")
    }
    fn refs(&self) -> Vec<u64> {
        self.list().iter().filter_map(Val::id).collect()
    }
    fn nums(&self) -> Vec<f64> {
        self.list().iter().filter_map(Val::num).collect()
    }
}

struct Scan<'a> {
    b: &'a [u8],
    i: usize,
}

impl Scan<'_> {
    fn skip(&mut self) {
        while self.i < self.b.len() {
            if self.b[self.i].is_ascii_whitespace() {
                self.i += 1;
            } else if self.b[self.i..].starts_with(b"/*") {
                self.i += 2;
                while self.i < self.b.len() && !self.b[self.i..].starts_with(b"*/") {
                    self.i += 1;
                }
                self.i = (self.i + 2).min(self.b.len());
            } else {
                break;
            }
        }
    }
    fn peek(&mut self) -> u8 {
        self.skip();
        self.b.get(self.i).copied().unwrap_or(0)
    }
    fn eat(&mut self, c: u8) -> bool {
        let y = self.peek() == c;
        self.i += y as usize;
        y
    }
    fn word(&mut self) -> String {
        self.skip();
        let a = self.i;
        while self.i < self.b.len() && (self.b[self.i].is_ascii_alphanumeric() || matches!(self.b[self.i], b'_' | b'-')) {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.b[a..self.i]).to_ascii_uppercase()
    }
    fn args(&mut self, deep: usize) -> Option<Vec<Val>> {
        if !self.eat(b'(') || deep > 60 {
            return None;
        }
        let mut v = vec![];
        loop {
            if self.eat(b')') {
                return Some(v);
            }
            v.push(self.val(deep + 1)?);
            if !self.eat(b',') && self.peek() != b')' {
                return None;
            }
        }
    }
    fn val(&mut self, deep: usize) -> Option<Val> {
        Some(match self.peek() {
            b'(' => Val::List(self.args(deep)?),
            b'#' => {
                self.i += 1;
                Val::Ref(self.word().parse().ok()?)
            }
            b'\'' => {
                let mut s = vec![];
                self.i += 1;
                loop {
                    match *self.b.get(self.i)? {
                        b'\'' if self.b.get(self.i + 1) == Some(&b'\'') => {
                            s.push(b'\'');
                            self.i += 2;
                        }
                        b'\'' => {
                            self.i += 1;
                            break;
                        }
                        c => {
                            s.push(c);
                            self.i += 1;
                        }
                    }
                }
                Val::Str(String::from_utf8_lossy(&s).into_owned())
            }
            b'"' => {
                self.i += 1;
                while *self.b.get(self.i)? != b'"' {
                    self.i += 1;
                }
                self.i += 1;
                Val::None
            }
            b'.' if self.b.get(self.i + 1).is_some_and(|c| c.is_ascii_alphabetic()) => {
                self.i += 1;
                let w = self.word();
                self.eat(b'.');
                Val::Word(w)
            }
            b'$' | b'*' => {
                self.i += 1;
                Val::None
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => {
                let a = self.i;
                self.i += 1;
                while self.i < self.b.len() && matches!(self.b[self.i], b'0'..=b'9' | b'.' | b'E' | b'e' | b'+' | b'-') {
                    self.i += 1;
                }
                Val::Num(std::str::from_utf8(&self.b[a..self.i]).ok()?.parse().ok()?)
            }
            c if c.is_ascii_alphabetic() => {
                let w = self.word();
                Val::Typed(w, self.args(deep)?)
            }
            _ => return None,
        })
    }
}

/// An entity: its name and what it holds, or several at once.
type Entity = Vec<(String, Vec<Val>)>;

fn parse(b: &[u8]) -> Res<HashMap<u64, Entity>> {
    let at = b.windows(5).position(|w| w.eq_ignore_ascii_case(b"DATA;")).ok_or("the file holds no data")?;
    let mut s = Scan { b, i: at + 5 };
    let mut all = HashMap::new();
    loop {
        if s.peek() != b'#' {
            // Another section, or the end.
            let w = s.word();
            if w == "ENDSEC" && s.eat(b';') {
                let rest = &b[s.i..];
                match rest.windows(5).position(|w| w.eq_ignore_ascii_case(b"DATA;")) {
                    Some(p) => {
                        s.i += p + 5;
                        continue;
                    }
                    None => break,
                }
            }
            if all.is_empty() {
                return Err("the file is broken".into());
            }
            break;
        }
        s.i += 1;
        let id = s.word().parse::<u64>();
        let mut e: Entity = vec![];
        let mut ok = s.eat(b'=');
        if ok && s.peek() == b'(' {
            s.i += 1;
            while ok && !s.eat(b')') {
                let w = s.word();
                match s.args(0) {
                    Some(a) if !w.is_empty() => e.push((w, a)),
                    _ => ok = false,
                }
            }
        } else if ok {
            let w = s.word();
            match s.args(0) {
                Some(a) => e.push((w, a)),
                None => ok = false,
            }
        }
        if !ok {
            return Err(format!("the file is broken near byte {}", s.i));
        }
        s.eat(b';');
        if let Ok(id) = id {
            all.insert(id, e);
        }
    }
    Ok(all)
}

struct In {
    all: HashMap<u64, Entity>,
    /// Millimetres and radians in one of the file's.
    len: f64,
    ang: f64,
    vs: HashMap<u64, V>,
    es: HashMap<(u64, u64, u64), (E, bool)>,
    curves: HashMap<u64, Curve>,
    /// Surfaces that are no entities of the file.
    known: HashMap<u64, Base>,
}

type Base = (Surf, bool);

impl In {
    fn get(&self, id: u64, name: &str) -> Option<&[Val]> {
        self.all.get(&id)?.iter().find(|e| e.0 == name).map(|e| &e.1[..])
    }
    fn kind(&self, id: u64) -> &str {
        self.all.get(&id).and_then(|e| e.first()).map_or("", |e| &e.0)
    }
    /// What an entity of one name holds; `n` at least.
    fn need(&self, id: u64, n: usize) -> Res<(&str, &[Val])> {
        let e = self.all.get(&id).and_then(|e| e.first()).filter(|e| e.1.len() >= n).ok_or_else(|| format!("entity #{id} is missing or incomplete"))?;
        Ok((&e.0, &e.1))
    }
    fn r(&self, v: &Val) -> Res<u64> {
        v.id().ok_or_else(|| "a reference is missing".to_string())
    }
    fn f(&self, v: &Val) -> Res<f64> {
        v.num().filter(|x| x.is_finite()).ok_or_else(|| "a number is missing".to_string())
    }
    fn coords(&self, id: u64) -> Res<DVec3> {
        let a = self.get(id, "CARTESIAN_POINT").or_else(|| self.get(id, "DIRECTION")).ok_or("a point is missing")?;
        let v = a.get(1).map(Val::nums).unwrap_or_default();
        Ok(DVec3::new(v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.0)))
    }
    fn point(&self, v: &Val) -> Res<DVec3> {
        Ok(self.coords(self.r(v)?)? * self.len)
    }
    fn way(&self, v: &Val) -> Option<DVec3> {
        self.coords(v.id()?).ok()?.try_normalize()
    }
    fn frame(&self, v: &Val) -> Res<Frame> {
        let (_, a) = self.need(self.r(v)?, 2)?;
        let o = self.point(&a[1])?;
        let z = a.get(2).and_then(|v| self.way(v)).unwrap_or(DVec3::Z);
        let x = a.get(3).and_then(|v| self.way(v)).unwrap_or(if z.cross(DVec3::X).length() > 1e-6 { DVec3::X } else { DVec3::Y });
        Ok(Frame::with_x(o, z, x))
    }
    fn full(k: &[f64], m: &[f64]) -> Vec<f64> {
        k.iter().zip(m).flat_map(|(k, m)| std::iter::repeat_n(*k, (*m as usize).min(40))).collect()
    }
    /// Knots for the kinds that do not say theirs.
    fn usual(name: &str, n: usize, deg: usize) -> Vec<f64> {
        match name {
            "UNIFORM_CURVE" | "UNIFORM_SURFACE" => (0..n + deg + 1).map(|i| i as f64 - deg as f64).collect(),
            "BEZIER_CURVE" | "BEZIER_SURFACE" => {
                let k = (n - 1) / deg;
                let mut v = vec![0.0; deg + 1];
                (1..k).for_each(|i| v.extend(vec![i as f64; deg]));
                v.extend(vec![k as f64; deg + 1]);
                v
            }
            _ => {
                let mut v = vec![0.0; deg + 1];
                v.extend((1..n - deg).map(|i| i as f64));
                v.extend(vec![(n - deg) as f64; deg + 1]);
                v
            }
        }
    }
    /// Cut to its range, so that it begins and ends at its first and last
    /// point.
    fn tidy(s: Spline) -> Res<Spline> {
        let ok = s.deg >= 1 && s.cps.len() > s.deg && s.knots.len() == s.cps.len() + s.deg + 1 && s.knots.windows(2).all(|w| w[1] >= w[0]) && s.range().1 > s.range().0 && s.w.iter().all(|w| *w > 0.0) && s.deg < crate::nurbs::MAX;
        if !ok {
            return Err("a spline of the file is broken".into());
        }
        let (a, b) = s.range();
        let (n, d) = (s.knots.len(), s.deg);
        let held = (0..=d).all(|i| s.knots[i] == a) && (0..=d).all(|i| s.knots[n - 1 - i] == b);
        let s = if held { s } else { s.held() };
        if s.knots.len() == s.cps.len() + d + 1 { Ok(s) } else { Err("a spline of the file is broken".into()) }
    }
    fn spline(&self, id: u64) -> Option<Res<Spline>> {
        let e = self.all.get(&id)?;
        let kind = e.iter().map(|e| &e.0[..]).find(|k| matches!(*k, "B_SPLINE_CURVE_WITH_KNOTS" | "QUASI_UNIFORM_CURVE" | "UNIFORM_CURVE" | "BEZIER_CURVE"))?;
        let one = e.len() == 1;
        let go = || -> Res<Spline> {
            let a = if one { &e[0].1[1..] } else { self.get(id, "B_SPLINE_CURVE").ok_or("a spline of the file is broken")? };
            if a.len() < 2 {
                return Err("a spline of the file is broken".into());
            }
            let deg = self.f(&a[0])? as usize;
            let cps: Vec<DVec3> = a[1].refs().into_iter().map(|i| Ok(self.coords(i)? * self.len)).collect::<Res<_>>()?;
            if deg < 1 || cps.len() <= deg {
                return Err("a spline of the file is broken".into());
            }
            let knots = if kind == "B_SPLINE_CURVE_WITH_KNOTS" {
                let k = if one { a.get(5..) } else { self.get(id, kind) }.filter(|k| k.len() >= 2).ok_or("a spline of the file is broken")?;
                Self::full(&k[1].nums(), &k[0].nums())
            } else {
                Self::usual(kind, cps.len(), deg)
            };
            let w = self.get(id, "RATIONAL_B_SPLINE_CURVE").and_then(|w| w.first()).map(Val::nums).filter(|w| w.len() == cps.len()).unwrap_or_default();
            let w = if w.iter().all(|x| (x - w[0]).abs() < 1e-12 * w[0].abs()) { vec![] } else { w };
            Self::tidy(Spline { deg, knots, cps, w })
        };
        Some(go())
    }
    /// A curve; the second is whether it is gone along the other way.
    fn curve(&mut self, id: u64, deep: usize) -> Res<Curve> {
        if let Some(c) = self.curves.get(&id) {
            return Ok(c.clone());
        }
        if deep > 8 {
            return Err("a curve refers to itself".into());
        }
        let c = if let Some(s) = self.spline(id) {
            Curve::Spline(s?)
        } else {
            let (kind, a) = self.need(id, 2)?;
            match kind {
                "LINE" => {
                    let o = self.point(&a[1])?;
                    let v = self.need(self.r(a.get(2).ok_or("a line is incomplete")?)?, 2)?.1;
                    Curve::Line { o, d: self.way(&v[1]).ok_or("a line has no direction")? }
                }
                "CIRCLE" => Curve::Circle { f: self.frame(&a[1])?, r: self.f(a.get(2).ok_or("a circle has no radius")?)? * self.len },
                "ELLIPSE" if a.len() > 3 => Curve::Ellipse { f: self.frame(&a[1])?, a: self.f(&a[2])? * self.len, b: self.f(&a[3])? * self.len },
                "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "TRIMMED_CURVE" => {
                    let i = self.r(&a[1])?;
                    return self.curve(i, deep + 1);
                }
                "POLYLINE" => {
                    let p: Vec<DVec3> = a[1].refs().into_iter().map(|i| Ok(self.coords(i)? * self.len)).collect::<Res<_>>()?;
                    let mut k = vec![0.0];
                    for w in p.windows(2) {
                        k.push(k.last().unwrap() + w[0].distance(w[1]).max(1e-12));
                    }
                    k.insert(0, 0.0);
                    k.push(*k.last().unwrap());
                    Curve::Spline(Self::tidy(Spline { deg: 1, knots: k, cps: p, w: vec![] })?)
                }
                "PARABOLA" | "HYPERBOLA" if a.len() > 2 => {
                    let f = self.frame(&a[1])?;
                    let p = self.f(&a[2])? * self.len;
                    // Exactly, as a conic: far enough for what is drawn.
                    if kind == "PARABOLA" {
                        let t = 100.0 * (1.0 + (1.0 / p).abs().sqrt());
                        let at = |u: f64| f.o + f.x * (p * u * u) + f.y * (2.0 * p * u);
                        let m = f.o - f.x * (p * t * t);
                        Curve::Spline(Spline { deg: 2, knots: vec![-t, -t, -t, t, t, t], cps: vec![at(-t), m, at(t)], w: vec![] })
                    } else {
                        let q = self.f(a.get(3).ok_or("a curve is incomplete")?)? * self.len;
                        let t = 4.0f64;
                        let at = |u: f64| f.o + f.x * (p * u.cosh()) + f.y * (q * u.sinh());
                        let m = f.o + f.x * (p / t.cosh());
                        Curve::Spline(Spline { deg: 2, knots: vec![-t, -t, -t, t, t, t], cps: vec![at(-t), m, at(t)], w: vec![1.0, t.cosh(), 1.0] })
                    }
                }
                k => return Err(format!("a curve of the kind {k} is not read")),
            }
        };
        self.curves.insert(id, c.clone());
        Ok(c)
    }
    /// A parabola or a hyperbola, exactly, from one point of it to another.
    fn conic(&self, mut id: u64, a: DVec3, b: DVec3) -> Option<Curve> {
        for _ in 0..8 {
            let (kind, v) = self.need(id, 2).ok()?;
            if matches!(kind, "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "TRIMMED_CURVE") {
                id = v[1].id()?;
                continue;
            }
            if !matches!(kind, "PARABOLA" | "HYPERBOLA") || v.len() < 3 {
                return None;
            }
            let (f, p) = (self.frame(&v[1]).ok()?, self.f(&v[2]).ok()? * self.len);
            let at = |x: f64, y: f64| f.o + f.x * x + f.y * y;
            let (cps, w) = if kind == "PARABOLA" {
                let [s, t] = [a, b].map(|q| f.local(q).y / (2.0 * p));
                ([at(p * s * s, 2.0 * p * s), at(p * s * t, p * (s + t)), at(p * t * t, 2.0 * p * t)], 1.0)
            } else {
                let q = self.f(v.get(3)?).ok()? * self.len;
                let [s, t] = [a, b].map(|x| (f.local(x).y / q).asinh());
                let (m, h) = (0.5 * (s + t), 0.5 * (t - s));
                ([at(p * s.cosh(), q * s.sinh()), at(p * m.cosh() / h.cosh(), q * m.sinh() / h.cosh()), at(p * t.cosh(), q * t.sinh())], h.cosh())
            };
            if cps[0].distance(cps[2]) < 1e-9 {
                return None;
            }
            return Some(Curve::Spline(Spline { deg: 2, knots: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], cps: cps.to_vec(), w: if w == 1.0 { vec![] } else { vec![1.0, w, 1.0] } }));
        }
        None
    }
    fn vertex(&mut self, id: u64) -> Res<V> {
        if let Some(v) = self.vs.get(&id) {
            return Ok(v.clone());
        }
        let (_, a) = self.need(id, 2)?;
        let v = vert(self.point(&a[1])?);
        self.vs.insert(id, v.clone());
        Ok(v)
    }
    /// The stretch of a curve from one vertex to the other.
    fn stretch(c: &Curve, v0: &V, v1: &V, along: bool) -> Res<(Curve, f64, f64, bool)> {
        let (p, q) = if along { (v0, v1) } else { (v1, v0) };
        let one = Arc::ptr_eq(p, q) || p.p.distance(q.p) < 1e-9;
        match c {
            Curve::Line { o, d } => {
                let (a, b) = ((p.p - *o).dot(*d), (q.p - *o).dot(*d));
                // (Some say it the wrong way round.)
                if b > a { Ok((c.clone(), a, b, along)) } else if a > b { Ok((c.clone(), b, a, !along)) } else { Err("an edge has no length".into()) }
            }
            Curve::Circle { f, .. } | Curve::Ellipse { f, .. } => {
                let at = |p: DVec3| if let Curve::Ellipse { f, a, b } = c { let l = f.local(p); (l.y / b).atan2(l.x / a).rem_euclid(TAU) } else { f.angle(p) };
                let a = at(p.p);
                let b = if one { a + TAU } else { wrap(at(q.p), a + 1e-9, TAU) };
                Ok((c.clone(), a, b, along))
            }
            Curve::Spline(s) => {
                let (lo, hi) = s.range();
                let closed = s.eval(lo)[0].distance(s.eval(hi)[0]) < 1e-5;
                let end = |p: DVec3, first: bool| {
                    // An end, if it is there as well as anywhere.
                    let e = if first { lo } else { hi };
                    let t = c.nearest(p, lo, hi);
                    if s.eval(e)[0].distance(p) < c.p(t).distance(p) + 1e-6 { e } else { t }
                };
                let (a, b) = (end(p.p, true), end(q.p, false));
                if one && closed {
                    let a = if a > hi - 1e-12 { lo } else { a };
                    if a <= lo {
                        return Ok((c.clone(), lo, hi, along));
                    }
                    let s = s.part(a, hi).then(&s.part(lo, a));
                    let (a, b) = s.range();
                    return Ok((Curve::Spline(s), a, b, along));
                }
                if b > a {
                    return Ok((c.clone(), a, b, along));
                }
                if closed {
                    let a = if a > hi - 1e-12 { lo } else { a };
                    let b = if b < lo + 1e-12 { hi } else { b };
                    if b > a {
                        return Ok((c.clone(), a, b, along));
                    }
                    let s = s.part(a, hi).then(&s.part(lo, b));
                    let (a, b) = s.range();
                    return Ok((Curve::Spline(s), a, b, along));
                }
                if a > b { Ok((c.clone(), b, a, !along)) } else { Err("an edge has no length".into()) }
            }
            _ => Err("an edge cannot be read".into()),
        }
    }
    /// An edge, and whether ours goes as the file's. `None` if it has no
    /// length.
    fn edge(&mut self, id: u64) -> Res<Option<(E, bool)>> {
        let (kind, a) = self.need(id, 5)?;
        if kind != "EDGE_CURVE" {
            return Err(format!("an edge of the kind {kind} is not read"));
        }
        let (v0, v1, c, along) = (self.r(&a[1])?, self.r(&a[2])?, self.r(&a[3])?, a[4].yes());
        let key = (v0, v1, id);
        if let Some(e) = self.es.get(&key) {
            return Ok(Some(e.clone()));
        }
        let (v0, v1) = (self.vertex(v0)?, self.vertex(v1)?);
        // (From the first of them to the second: the way it goes is known.)
        let conic = self.conic(c, v0.p, v1.p);
        let (c, along) = if let Some(c) = conic { (c, true) } else { (self.curve(c, 0)?, along) };
        let (c, a, b, fwd) = match Self::stretch(&c, &v0, &v1, along) {
            Ok(x) => x,
            Err(_) if v0.p.distance(v1.p) < 1e-5 => return Ok(None),
            Err(e) => return Err(e),
        };
        let (p, q) = if fwd { (v0, v1) } else { (v1, v0) };
        let e = (edge(c, a, b, p, q), fwd);
        self.es.insert(key, e.clone());
        Ok(Some(e))
    }
    /// A surface, and whether its normal is the other way than the file's.
    /// `reach`: where it is needed.
    fn surface(&mut self, id: u64, reach: &Bbox, deep: usize) -> Res<Base> {
        if deep > 8 {
            return Err("a surface refers to itself".into());
        }
        if let Some(s) = self.known.get(&id) {
            return Ok(s.clone());
        }
        let e = self.all.get(&id).ok_or("a surface is missing")?;
        if let Some(kind) = e.iter().map(|e| e.0.clone()).find(|k| matches!(&k[..], "B_SPLINE_SURFACE_WITH_KNOTS" | "QUASI_UNIFORM_SURFACE" | "UNIFORM_SURFACE" | "BEZIER_SURFACE")) {
            let one = e.len() == 1;
            let bad = || "a spline surface of the file is broken".to_string();
            let a = if one { &e[0].1[1..] } else { self.get(id, "B_SPLINE_SURFACE").ok_or_else(bad)? };
            if a.len() < 3 {
                return Err(bad());
            }
            let (du, dv) = (self.f(&a[0])? as usize, self.f(&a[1])? as usize);
            let rows: Vec<Vec<DVec3>> = a[2].list().iter().map(|r| r.refs().into_iter().map(|i| Ok(self.coords(i)? * self.len)).collect::<Res<_>>()).collect::<Res<_>>()?;
            let (nu, nv) = (rows.len(), rows.first().map_or(0, Vec::len));
            if du < 1 || dv < 1 || nu <= du || nv <= dv || rows.iter().any(|r| r.len() != nv) || du.max(dv) >= crate::nurbs::MAX {
                return Err(bad());
            }
            let (ku, kv) = if kind == "B_SPLINE_SURFACE_WITH_KNOTS" {
                let k = if one { a.get(7..) } else { self.get(id, &kind) }.filter(|k| k.len() >= 4).ok_or_else(bad)?;
                (Self::full(&k[2].nums(), &k[0].nums()), Self::full(&k[3].nums(), &k[1].nums()))
            } else {
                (Self::usual(&kind, nu, du), Self::usual(&kind, nv, dv))
            };
            let up = |k: &[f64]| k.windows(2).all(|w| w[1] >= w[0]);
            if ku.len() != nu + du + 1 || kv.len() != nv + dv + 1 || !up(&ku) || !up(&kv) || ku[nu] <= ku[du] || kv[nv] <= kv[dv] {
                return Err(bad());
            }
            let w: Vec<f64> = self.get(id, "RATIONAL_B_SPLINE_SURFACE").and_then(|w| w.first()).map(|w| w.list().iter().flat_map(Val::nums).collect()).unwrap_or_default();
            let w = if w.len() != nu * nv || w.iter().any(|x| !(*x > 0.0)) || w.iter().all(|x| (x - w[0]).abs() < 1e-12 * w[0].abs()) { vec![] } else { w };
            let cps: Vec<DVec3> = rows.into_iter().flatten().collect();
            return Ok((Surf::Sheet(held(du, dv, ku, kv, cps, w)), false));
        }
        let (kind, a) = self.need(id, 2)?;
        let kind = kind.to_string();
        let a = a.to_vec();
        let short = || "a surface is incomplete".to_string();
        Ok(match &kind[..] {
            "PLANE" => (Surf::Plane { f: self.frame(&a[1])? }, false),
            "CYLINDRICAL_SURFACE" => (Surf::Cylinder { f: self.frame(&a[1])?, r: self.f(a.get(2).ok_or_else(short)?)? * self.len }, false),
            "CONICAL_SURFACE" if a.len() > 3 => {
                let k = (self.f(&a[3])? * self.ang).tan();
                let (f, r) = (self.frame(&a[1])?, self.f(&a[2])? * self.len);
                (if k.abs() < 1e-12 { Surf::Cylinder { f, r } } else { Surf::Cone { f, r, k } }, false)
            }
            "SPHERICAL_SURFACE" => (Surf::Sphere { f: self.frame(&a[1])?, r: self.f(a.get(2).ok_or_else(short)?)? * self.len }, false),
            "TOROIDAL_SURFACE" | "DEGENERATE_TOROIDAL_SURFACE" if a.len() > 3 => {
                let s = Surf::Torus { f: self.frame(&a[1])?, r: self.f(&a[2])? * self.len, t: self.f(&a[3])? * self.len };
                // (The last says whether the outside is meant.)
                let within = kind.starts_with("DEG") && a.get(4).is_some_and(|x| !x.yes());
                (if within { inner_part(&s) } else { s }, false)
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let c = self.r(&a[1])?;
                let c = self.curve(c, 0)?;
                let v = self.need(self.r(a.get(2).ok_or_else(short)?)?, 2)?.1.to_vec();
                let d = self.way(&v[1]).ok_or_else(short)?;
                let (t0, t1) = match &c {
                    Curve::Spline(s) => s.range(),
                    _ => (0.0, TAU),
                };
                // As far as it is needed.
                let on: Vec<f64> = (0..=32).map(|i| c.p(t0 + (t1 - t0) * i as f64 / 32.0).dot(d)).collect();
                let h: Vec<f64> = reach.corners().iter().map(|p| p.dot(d)).collect();
                let least = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
                let most = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let (lo, hi) = (least(&h) - most(&on) - 1.0, most(&h) - least(&on) + 1.0);
                let p = Piece { c, a: t0, b: t1 }.map(&Tr::translation(d * lo));
                let (s, against) = moved_surface(&p.c, p.a, p.b, d, hi - lo);
                (s, against)
            }
            "SURFACE_OF_REVOLUTION" => {
                let c = self.r(&a[1])?;
                let c = self.curve(c, 0)?;
                let ax = self.need(self.r(a.get(2).ok_or_else(short)?)?, 2)?.1.to_vec();
                let (o, z) = (self.point(&ax[1])?, ax.get(2).and_then(|v| self.way(v)).unwrap_or(DVec3::Z));
                let (t0, t1) = match &c {
                    Curve::Spline(s) => s.range(),
                    Curve::Line { o, d } => {
                        let m = (reach.mid() - *o).dot(*d);
                        (m - reach.size() - 1.0, m + reach.size() + 1.0)
                    }
                    _ => (0.0, TAU),
                };
                // Not over the axis.
                let (mut t0, mut t1) = (t0, t1);
                if let Curve::Line { o: p, d } = &c {
                    let off = |t: f64| { let q = *p + *d * t - o; q - z * q.dot(z) };
                    let m = off(0.5 * (t0 + t1));
                    if off(t0).dot(m) < 0.0 {
                        t0 = bisect(t0, 0.5 * (t0 + t1), off(t0).dot(m), |t| off(t).dot(m));
                    }
                    if off(t1).dot(m) < 0.0 {
                        t1 = bisect(0.5 * (t0 + t1), t1, m.dot(m), |t| off(t).dot(m));
                    }
                }
                let (s, against) = turned_surface(&c, t0, t1, o, z, TAU).ok_or("a surface turns about itself")?;
                (s, !against)
            }
            "RECTANGULAR_TRIMMED_SURFACE" | "CURVE_BOUNDED_SURFACE" => {
                let i = self.r(&a[1])?;
                let (s, t) = self.surface(i, reach, deep + 1)?;
                let back = kind.starts_with('R') && (a.get(6).is_some_and(|x| !x.yes()) != a.get(7).is_some_and(|x| !x.yes()));
                (s, t != back)
            }
            "OFFSET_SURFACE" => {
                let i = self.r(&a[1])?;
                let d = self.f(a.get(2).ok_or_else(short)?)? * self.len;
                let (s, t) = self.surface(i, &reach.grow(d.abs()), deep + 1)?;
                (s.offset(if t { -d } else { d }).ok_or("a surface cannot be offset so far")?, t)
            }
            k => return Err(format!("a surface of the kind {k} is not read")),
        })
    }
    fn face(&mut self, id: u64) -> Res<Option<F>> {
        let (kind, a) = self.need(id, 4)?;
        if !matches!(kind, "ADVANCED_FACE" | "FACE_SURFACE") {
            return Err(format!("a face of the kind {kind} is not read"));
        }
        let (bounds, s, same) = (a[1].refs(), self.r(&a[2])?, a[3].yes());
        let mut loops: Vec<Loop> = vec![];
        for b in bounds {
            let (_, a) = self.need(b, 3)?;
            let (l, fwd) = (self.r(&a[1])?, a[2].yes());
            let (kind, a) = self.need(l, 2)?;
            let mut one: Loop = vec![];
            match kind {
                "VERTEX_LOOP" => continue,
                "EDGE_LOOP" => {
                    for o in a[1].refs() {
                        let (kind, a) = self.need(o, 1)?;
                        let (e, d) = if kind == "ORIENTED_EDGE" { (self.r(a.get(3).ok_or("an edge is incomplete")?)?, a.get(4).is_none_or(Val::yes)) } else { (o, true) };
                        if let Some((e, own)) = self.edge(e)? {
                            one.push(Co::new(&e, d == own));
                        }
                    }
                }
                "POLY_LOOP" => {
                    let p: Vec<u64> = a[1].refs();
                    let vs: Vec<V> = p
                        .iter()
                        .map(|i| {
                            if let Some(v) = self.vs.get(i) {
                                return Ok(v.clone());
                            }
                            let v = vert(self.coords(*i)? * self.len);
                            self.vs.insert(*i, v.clone());
                            Ok(v)
                        })
                        .collect::<Res<_>>()?;
                    for i in 0..p.len() {
                        let (x, y) = (p[i], p[(i + 1) % p.len()]);
                        let k = (x.min(y), x.max(y), 0);
                        let (v, w) = (&vs[i], &vs[(i + 1) % p.len()]);
                        if v.p.distance(w.p) < 1e-9 {
                            continue;
                        }
                        let e = self.es.entry(k).or_insert_with(|| if x < y { (line_edge(v, w), true) } else { (line_edge(w, v), true) }).0.clone();
                        one.push(Co::new(&e, x < y));
                    }
                }
                k => return Err(format!("a loop of the kind {k} is not read")),
            }
            if !fwd {
                one = crate::make::back(&one);
            }
            loops.push(one);
        }
        // An edge gone along both ways is no edge here.
        let mut i = 0;
        while i < loops.len() {
            let l = &loops[i];
            let n = l.len();
            let pair = (0..n).find_map(|j| (j + 1..n).find(|k| Arc::ptr_eq(&l[j].e, &l[*k].e) && l[j].fwd != l[*k].fwd).map(|k| (j, k)));
            let Some((j, k)) = pair else {
                i += 1;
                continue;
            };
            let inner: Loop = l[j + 1..k].to_vec();
            let outer: Loop = l[k + 1..].iter().chain(&l[..j]).cloned().collect();
            loops[i] = outer;
            loops.insert(i + 1, inner);
        }
        // Nor is one that two rings of the face have, as a whole tube has.
        let twice = |v: &[Loop]| {
            let mut seen = HashSet::new();
            v.len() > 1 && v.iter().flatten().any(|c| !seen.insert(Arc::as_ptr(&c.e)))
        };
        while let Some((i, j, k, l)) = twice(&loops).then_some(0..loops.len()).unwrap_or(0..0).find_map(|i| (i + 1..loops.len()).find_map(|j| loops[i].iter().enumerate().find_map(|(k, c)| loops[j].iter().position(|o| Arc::ptr_eq(&o.e, &c.e) && o.fwd != c.fwd).map(|l| (i, j, k, l))))) {
            let b = loops.remove(j);
            let a = &loops[i];
            loops[i] = a[..k].iter().chain(&b[l + 1..]).chain(&b[..l]).chain(&a[k + 1..]).cloned().collect();
        }
        loops.retain(|l| !l.is_empty());
        let mut reach = loops.iter().flatten().fold(Bbox::EMPTY, |b, c| b.join(c.e.bbox()));
        if reach.is_empty() {
            reach = Bbox::of([DVec3::ZERO]);
        }
        let (s, against) = self.surface(s, &reach, 0)?;
        if loops.is_empty() && !matches!(s, Surf::Sphere { .. } | Surf::Torus { .. } | Surf::Sheet(_)) {
            return Ok(None);
        }
        // On the part of a wide ring that is inside it?
        let off = |s: &Surf| loops.iter().flatten().map(|c| s.sd(c.e.mid()).abs()).fold(0.0, f64::max);
        let s = if s.waist().is_some() && off(&s) > 1e-3 { Some(inner_part(&s)).filter(|x| off(x) < 1e-3).unwrap_or(s) } else { s };
        // Rings round a tube that meets itself hang together there, by a point.
        if matches!(s, Surf::Torus { r, t, .. } if r < t + 1e-6) {
            loops = loops.into_iter().flat_map(|l| if l.len() > 1 && l.iter().all(|c| c.e.closed()) { l.into_iter().map(|c| vec![c]).collect() } else { vec![l] }).collect();
        }
        // A whole spline, its sides being its edges.
        if let (true, Surf::Sheet(x)) = (loops.is_empty(), &s) {
            if !x.closed_u || (!x.closed_v && s.poles().len() < 2) {
                let [(a, b), (c, d)] = x.range();
                return Ok(Some(sheets::patch(&s, same == against, DVec2::new(a, c), DVec2::new(b, d))));
            }
        }
        Ok(Some(face(s, same == against, loops)))
    }
    fn faces(&mut self, ids: &[u64], turned: bool, from: &mut HashMap<u64, u64>) -> Res<Vec<F>> {
        let mut out = vec![];
        for i in ids {
            if let Some(f) = self.face(*i)? {
                let f = if turned { f.turned() } else { f };
                from.insert(f.id, *i);
                out.push(f);
            }
        }
        Ok(out)
    }
    fn shell(&mut self, id: u64, from: &mut HashMap<u64, u64>) -> Res<Vec<F>> {
        let (kind, a) = self.need(id, 2)?;
        match kind {
            "ORIENTED_CLOSED_SHELL" | "ORIENTED_OPEN_SHELL" if a.len() > 3 => {
                let (s, same) = (self.r(&a[2])?, a[3].yes());
                let f = self.need(s, 2)?.1[1].refs();
                self.faces(&f, !same, from)
            }
            _ => {
                let f = a[1].refs();
                self.faces(&f, false, from)
            }
        }
    }
    /// The bodies an item stands for.
    fn bodies(&mut self, id: u64) -> Res<Vec<(Body, HashMap<u64, u64>)>> {
        let mut from = HashMap::new();
        let Ok((kind, a)) = self.need(id, 2) else { return Ok(vec![]) };
        let (kind, a) = (kind.to_string(), a.to_vec());
        Ok(match &kind[..] {
            "MANIFOLD_SOLID_BREP" | "FACETED_BREP" | "BREP_WITH_VOIDS" => {
                let mut f = self.shell(self.r(&a[1])?, &mut from)?;
                let outer = agreed(Body::new(f.clone()), &mut from);
                let outer = if outer.closed() { outer } else { mended(outer, &mut from) };
                f = if outer.closed() && outer.volume() < 0.0 { renamed(outer.turned(), &outer, &mut from).faces } else { outer.faces };
                for v in a.get(2).map(Val::refs).unwrap_or_default() {
                    let b = Body::new(self.shell(v, &mut from)?);
                    let b = agreed(b, &mut from);
                    let b = if b.closed() { b } else { mended(b, &mut from) };
                    f.extend(if b.closed() && b.volume() > 0.0 { renamed(b.turned(), &b, &mut from).faces } else { b.faces });
                }
                vec![(Body::new(f), from)]
            }
            "SHELL_BASED_SURFACE_MODEL" | "FACE_BASED_SURFACE_MODEL" | "CONNECTED_FACE_SET" | "OPEN_SHELL" | "CLOSED_SHELL" => {
                let shells = if kind.ends_with("MODEL") { a[1].refs() } else { vec![id] };
                let mut out = vec![];
                for s in shells {
                    let mut from = HashMap::new();
                    let b = Body::new(self.shell(s, &mut from)?);
                    let b = agreed(b, &mut from);
                    let b = if b.closed() { b } else { mended(b, &mut from) };
                    let b = if b.closed() && b.volume() < 0.0 { renamed(b.turned(), &b, &mut from) } else { b };
                    out.push((b, from));
                }
                out
            }
            _ => vec![],
        })
    }
    /// What a length or an angle of a unit is in ours.
    fn unit(&self, id: u64, deep: usize) -> Option<f64> {
        if let Some(a) = self.get(id, "CONVERSION_BASED_UNIT") {
            let m = self.all.get(&a.get(1)?.id()?)?.first()?;
            return Some(m.1.first()?.num()? * if deep < 5 { self.unit(m.1.get(1)?.id()?, deep + 1)? } else { 1.0 });
        }
        let a = self.get(id, "SI_UNIT")?;
        let word = |v: Option<&Val>| if let Some(Val::Word(w)) = v { w.clone() } else { String::new() };
        let k = match &word(a.get(a.len() - 2))[..] {
            "KILO" => 1e3,
            "DECI" => 1e-1,
            "CENTI" => 1e-2,
            "MILLI" => 1e-3,
            "MICRO" => 1e-6,
            "NANO" => 1e-9,
            _ => 1.0,
        };
        Some(k * if word(a.last()) == "METRE" { 1000.0 } else { 1.0 })
    }
    fn units(&self, rep: u64) -> (f64, f64) {
        let (mut l, mut a) = (1.0, 1.0);
        let cx = self.all.get(&rep).and_then(|e| e.iter().find_map(|e| e.1.iter().rev().find_map(Val::id)));
        let Some(u) = cx.and_then(|c| self.get(c, "GLOBAL_UNIT_ASSIGNED_CONTEXT")) else { return (l, a) };
        for i in u.first().map(Val::refs).unwrap_or_default() {
            let Some(x) = self.unit(i, 0).filter(|x| *x > 0.0) else { continue };
            if self.get(i, "LENGTH_UNIT").is_some() {
                l = x;
            } else if self.get(i, "PLANE_ANGLE_UNIT").is_some() {
                a = x;
            }
        }
        (l, a)
    }
    /// The color a style has somewhere within it.
    fn color(&self, id: u64, deep: usize) -> Option<Color> {
        let e = self.all.get(&id)?;
        for (kind, a) in e {
            if kind == "COLOUR_RGB" {
                let v: Vec<f32> = a.iter().filter_map(|x| x.num()).map(|x| x as f32).collect();
                return (v.len() == 3).then(|| Color { r: v[0], g: v[1], b: v[2] });
            }
            if kind == "DRAUGHTING_PRE_DEFINED_COLOUR" {
                let Some(Val::Str(n)) = a.first() else { return None };
                let c = match &n.to_ascii_lowercase()[..] {
                    "red" => [1.0, 0.0, 0.0],
                    "green" => [0.0, 1.0, 0.0],
                    "blue" => [0.0, 0.0, 1.0],
                    "yellow" => [1.0, 1.0, 0.0],
                    "magenta" => [1.0, 0.0, 1.0],
                    "cyan" => [0.0, 1.0, 1.0],
                    "black" => [0.0; 3],
                    _ => [1.0; 3],
                };
                return Some(Color { r: c[0], g: c[1], b: c[2] });
            }
            if deep < 8 {
                let mut v: Vec<u64> = a.iter().filter_map(Val::id).collect();
                v.extend(a.iter().flat_map(Val::refs));
                // Those of lines are not meant.
                if let Some(c) = v.into_iter().filter(|i| !self.kind(*i).starts_with("CURVE_STYLE")).find_map(|i| self.color(i, deep + 1)) {
                    return Some(c);
                }
            }
        }
        None
    }
}

/// Neighbours go opposite ways along the edge they share. Files are found in
/// which some face does not, its loops being against its normal: they are
/// turned, the normals are right. It matters on a torus and the like, where
/// either side of a ring could be the face.
fn agreed(b: Body, from: &mut HashMap<u64, u64>) -> Body {
    let uses = b.uses();
    let pairs: Vec<(usize, usize, bool)> = uses.values().filter_map(|u| if let [x, y] = u[..] { (x.0 != y.0).then(|| (x.0, y.0, b.co(x).fwd != b.co(y).fwd)) } else { None }).collect();
    if pairs.iter().all(|p| p.2) {
        return b;
    }
    let n = b.faces.len();
    let mut by: Vec<Vec<(usize, bool)>> = vec![vec![]; n];
    for (i, j, ok) in pairs {
        by[i].push((j, ok));
        by[j].push((i, ok));
    }
    let mut turn: Vec<Option<bool>> = vec![None; n];
    let mut faces = b.faces.clone();
    for s in 0..n {
        if turn[s].is_some() {
            continue;
        }
        turn[s] = Some(false);
        let (mut all, mut k) = (vec![s], 0);
        while k < all.len() {
            let i = all[k];
            k += 1;
            for (j, ok) in &by[i] {
                let want = turn[i].unwrap() == *ok;
                match turn[*j] {
                    None => {
                        turn[*j] = Some(want);
                        all.push(*j);
                    }
                    Some(t) if t != want => return b,
                    _ => {}
                }
            }
        }
        // Either these or the others: as most of those say that can be only
        // one way round.
        let sure = all.iter().filter(|i| matches!(b.faces[**i].s, Surf::Plane { .. } | Surf::Cylinder { .. } | Surf::Cone { .. }));
        let vote: i32 = sure.map(|i| if (b.faces[*i].props().area() > 0.0) == turn[*i].unwrap() { -1 } else { 1 }).sum();
        for i in all {
            if turn[i].unwrap() == (vote >= 0) {
                let f = &b.faces[i];
                let x = face(f.s.clone(), f.flip, f.loops.iter().map(|l| crate::make::back(l)).collect());
                if let Some(o) = from.get(&f.id).copied() {
                    from.insert(x.id, o);
                }
                faces[i] = x;
            }
        }
    }
    Body::new(faces)
}

/// Faces that each had edges of their own, joined.
fn mended(b: Body, from: &mut HashMap<u64, u64>) -> Body {
    let mut best = b.clone();
    for tol in [1e-5, 1e-4, 1e-3, 1e-2] {
        let (k, f) = sheets::knit(&b.faces, tol);
        for [n, o] in f {
            if let Some(x) = from.get(&o).copied() {
                from.insert(n, x);
            }
        }
        let done = k.closed();
        best = k;
        if done {
            break;
        }
    }
    best
}

/// The same faces under other names.
fn renamed(new: Body, old: &Body, from: &mut HashMap<u64, u64>) -> Body {
    for (n, o) in new.faces.iter().zip(&old.faces) {
        if let Some(x) = from.get(&o.id).copied() {
            from.insert(n.id, x);
        }
    }
    new
}

/// What a ring as wide as that has inside, where it goes through itself: not
/// one of our surfaces, so as a spline from point to point on the axis.
fn inner_part(s: &Surf) -> Surf {
    s.waist().map_or_else(|| s.clone(), |w| Surf::Sheet(s.sheet((0.0, TAU), (w, TAU - w))))
}

/// A spline surface whose ends are held by full knots.
fn held(du: usize, dv: usize, ku: Vec<f64>, kv: Vec<f64>, cps: Vec<DVec3>, w: Vec<f64>) -> Sheet {
    let full = |d: usize, k: &[f64]| (0..=d).all(|i| k[i] == k[d]) && (0..=d).all(|i| k[k.len() - 1 - i] == k[k.len() - 1 - d]);
    if full(du, &ku) && full(dv, &kv) {
        return Sheet::new(du, dv, ku, kv, cps, w);
    }
    // Each row and then each column cut to its range, in homogeneous points.
    let cut = |d: usize, k: &[f64], rows: Vec<(Vec<DVec3>, Vec<f64>)>| -> (Vec<f64>, Vec<(Vec<DVec3>, Vec<f64>)>) {
        let mut knots = vec![];
        let out = rows
            .into_iter()
            .map(|(p, w)| {
                let hom = Spline { deg: d, knots: k.to_vec(), cps: p.iter().zip(&w).map(|(p, w)| *p * *w).collect(), w: vec![] }.held();
                let own = Spline { deg: d, knots: k.to_vec(), cps: w.iter().map(|w| DVec3::splat(*w)).collect(), w: vec![] }.held();
                knots = hom.knots.clone();
                let w: Vec<f64> = own.cps.iter().map(|p| p.x).collect();
                (hom.cps.iter().zip(&w).map(|(p, w)| *p / *w).collect(), w)
            })
            .collect();
        (knots, out)
    };
    let nv = kv.len() - dv - 1;
    let plain = w.is_empty();
    let w = if plain { vec![1.0; cps.len()] } else { w };
    let rows: Vec<(Vec<DVec3>, Vec<f64>)> = cps.chunks(nv).zip(w.chunks(nv)).map(|(p, w)| (p.to_vec(), w.to_vec())).collect();
    let (kv, rows) = cut(dv, &kv, rows);
    let nv = rows[0].0.len();
    let cols = (0..nv).map(|j| (rows.iter().map(|r| r.0[j]).collect(), rows.iter().map(|r| r.1[j]).collect())).collect();
    let (ku, cols) = cut(du, &ku, cols);
    let nu = cols[0].0.len();
    let cps = (0..nu).flat_map(|i| cols.iter().map(move |c| c.0[i])).collect();
    let w = if plain { vec![] } else { (0..nu).flat_map(|i| cols.iter().map(move |c| c.1[i])).collect() };
    Sheet::new(du, dv, ku, kv, cps, w)
}

fn frame_tr(from: &Frame, to: &Frame) -> Tr {
    let m = DMat3::from_cols(to.x, to.y, to.z) * DMat3::from_cols(from.x, from.y, from.z).transpose();
    Tr { m, s: 1.0, t: to.o - m * from.o }
}

/// One after the other.
fn after(a: &Tr, b: &Tr) -> Tr {
    Tr { m: b.m * a.m, s: a.s * b.s, t: b.p(a.t) }
}

/// A shape of the file put somewhere in another.
struct Use {
    child: u64,
    at: Tr,
}

pub fn read(bytes: &[u8]) -> Res<Vec<Solid>> {
    let mut x = In { all: parse(bytes)?, len: 1.0, ang: 1.0, vs: HashMap::new(), es: HashMap::new(), curves: HashMap::new(), known: HashMap::new() };
    let mut ids: Vec<u64> = x.all.keys().copied().collect();
    ids.sort();
    // The shapes, and which are used in which.
    let is_rep = |x: &In, i: u64| x.all[&i].iter().any(|e| e.0.ends_with("REPRESENTATION") && !e.0.contains("DEFINITION") && !e.0.contains("PRESENTATION_REPRESENTATION") && !e.0.starts_with("CONTEXT_"));
    let reps: Vec<u64> = ids.iter().copied().filter(|i| is_rep(&x, *i) && x.all[i][0].1.len() >= 3).collect();
    let mut alike: HashMap<u64, Vec<u64>> = HashMap::new();
    let mut within: HashMap<u64, Vec<Use>> = HashMap::new();
    let mut child: HashSet<u64> = HashSet::new();
    // The shape of each product.
    let mut of_def: HashMap<u64, Vec<u64>> = HashMap::new();
    for i in &ids {
        if let Some([d, r, ..]) = x.get(*i, "SHAPE_DEFINITION_REPRESENTATION") {
            if let (Some(d), Some(r)) = (d.id().and_then(|d| x.get(d, "PRODUCT_DEFINITION_SHAPE")).and_then(|d| d.get(2)).and_then(Val::id), r.id()) {
                of_def.entry(d).or_default().push(r);
            }
        }
    }
    let mut lower: HashMap<u64, u64> = HashMap::new();
    for i in &ids {
        if let Some([r, s, ..]) = x.get(*i, "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION") {
            let n = s.id().and_then(|s| x.get(s, "PRODUCT_DEFINITION_SHAPE")).and_then(|s| s.get(2)).and_then(Val::id);
            let part = n.and_then(|n| x.get(n, "NEXT_ASSEMBLY_USAGE_OCCURRENCE")).and_then(|a| a.get(4)).and_then(Val::id);
            if let (Some(r), Some(p)) = (r.id(), part) {
                lower.insert(r, p);
            }
        }
    }
    let mut pairs: Vec<(u64, [u64; 2], Option<u64>)> = vec![];
    for i in &ids {
        let e = &x.all[i];
        let Some(a) = e.iter().find(|e| matches!(&e.0[..], "REPRESENTATION_RELATIONSHIP" | "SHAPE_REPRESENTATION_RELATIONSHIP") && e.1.len() >= 4).map(|e| &e.1) else { continue };
        let (Some(p), Some(q)) = (a[2].id(), a[3].id()) else { continue };
        let t = e.iter().find(|e| e.0 == "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION").and_then(|e| e.1.last()).and_then(Val::id);
        pairs.push((*i, [p, q], t));
    }
    for (_, [p, q], t) in &pairs {
        if t.is_none() {
            alike.entry(*p).or_default().push(*q);
            alike.entry(*q).or_default().push(*p);
        }
    }
    let same = |a: u64, b: u64| -> bool {
        let (mut todo, mut seen) = (vec![a], HashSet::new());
        while let Some(i) = todo.pop() {
            if i == b {
                return true;
            }
            if seen.insert(i) {
                todo.extend(alike.get(&i).into_iter().flatten());
            }
        }
        false
    };
    for (i, [p, q], t) in &pairs {
        let Some(t) = t else { continue };
        // The first is put into the second, unless the second is the part.
        let part = lower.get(i).and_then(|d| of_def.get(d));
        let swap = part.is_some_and(|r| !r.iter().any(|r| same(*r, *p)) && r.iter().any(|r| same(*r, *q)));
        let (c, host) = if swap { (*q, *p) } else { (*p, *q) };
        let at = if let Some([_, _, a, b, ..]) = x.get(*t, "ITEM_DEFINED_TRANSFORMATION") {
            let (a, b) = if swap { (b.clone(), a.clone()) } else { (a.clone(), b.clone()) };
            x.len = x.units(c).0;
            let a = x.frame(&a)?;
            x.len = x.units(host).0;
            frame_tr(&a, &x.frame(&b)?)
        } else {
            x.len = x.units(host).0;
            operator(&x, *t)?
        };
        child.insert(c);
        within.entry(host).or_default().push(Use { child: c, at });
    }
    for r in &reps {
        for m in x.all[r][0].1[1].refs() {
            let Some([_, s, t, ..]) = x.get(m, "MAPPED_ITEM").or_else(|| x.get(m, "REPRESENTATION_MAP")) else { continue };
            let Some((o, c)) = s.id().and_then(|s| x.get(s, "REPRESENTATION_MAP")).and_then(|a| Some((a.first()?.clone(), a.get(1)?.id()?))) else { continue };
            let Some(t) = t.id() else { continue };
            x.len = x.units(*r).0;
            let to = operator(&x, t)?;
            x.len = x.units(c).0;
            let from = operator(&x, o.id().unwrap_or(t))?;
            let back = Tr { m: from.m.transpose(), s: 1.0 / from.s, t: -(from.m.transpose() * from.t) / from.s };
            child.insert(c);
            within.entry(*r).or_default().push(Use { child: c, at: after(&back, &to) });
        }
    }
    // Colors.
    let mut color: HashMap<u64, Color> = HashMap::new();
    for i in &ids {
        if let Some([_, s, t, ..]) = x.get(*i, "STYLED_ITEM").or_else(|| x.get(*i, "OVER_RIDING_STYLED_ITEM")) {
            if let (Some(c), Some(t)) = (s.refs().into_iter().find_map(|s| x.color(s, 0)), t.id()) {
                color.insert(t, c);
            }
        }
    }
    // From the shapes that are in no other, down.
    let held_by = |r: u64| -> bool { child.iter().any(|c| same(*c, r)) };
    let mut todo: Vec<(u64, Tr, usize)> = reps.iter().rev().filter(|r| !held_by(**r)).map(|r| (*r, Tr::translation(DVec3::ZERO), 0)).collect();
    let mut began: HashSet<u64> = HashSet::new();
    let mut made: HashMap<u64, Vec<Solid>> = HashMap::new();
    let mut out: Vec<Solid> = vec![];
    while let Some((r, at, deep)) = todo.pop() {
        if deep == 0 && began.contains(&r) {
            continue;
        }
        // It and those that are the same shape.
        let (mut all, mut next) = (vec![], vec![r]);
        while let Some(i) = next.pop() {
            if !all.contains(&i) {
                all.push(i);
                next.extend(alike.get(&i).into_iter().flatten());
            }
        }
        if deep == 0 {
            began.extend(&all);
        }
        for r in all {
            if deep < 40 {
                for u in within.get(&r).into_iter().flatten() {
                    todo.push((u.child, after(&u.at, &at), deep + 1));
                }
            }
            if !reps.contains(&r) {
                continue;
            }
            if !made.contains_key(&r) {
                let u = x.units(r);
                if u != (x.len, x.ang) {
                    // (Entities are seldom shared between units.)
                    (x.vs, x.es, x.curves) = Default::default();
                }
                (x.len, x.ang) = u;
                let mut v = vec![];
                for i in x.all[&r][0].1[1].refs() {
                    for (b, from) in x.bodies(i)? {
                        let mut s: Solid = b.into();
                        s.paint(color.get(&i).copied(), |f| from.get(&f).and_then(|f| color.get(f)).copied());
                        v.push(s);
                    }
                }
                made.insert(r, v);
            }
            let still = at == Tr::translation(DVec3::ZERO);
            out.extend(made[&r].iter().map(|s| if still { s.share() } else { s.mapped(&at, false) }));
        }
    }
    if out.is_empty() {
        // Bodies that no shape lists.
        (x.len, x.ang) = reps.first().map_or((1.0, 1.0), |r| x.units(*r));
        for i in &ids {
            if matches!(x.kind(*i), "MANIFOLD_SOLID_BREP" | "FACETED_BREP" | "BREP_WITH_VOIDS" | "SHELL_BASED_SURFACE_MODEL") {
                out.extend(x.bodies(*i)?.into_iter().map(|(b, _)| Solid::from(b)));
            }
        }
    }
    if out.is_empty() {
        return Err("there are no bodies in the file".into());
    }
    Ok(out)
}

/// A placement, or a move with a scale.
fn operator(x: &In, id: u64) -> Res<Tr> {
    if let Some(a) = x.get(id, "CARTESIAN_TRANSFORMATION_OPERATOR_3D").or_else(|| x.get(id, "CARTESIAN_TRANSFORMATION_OPERATOR")) {
        let n = a.len();
        // (name,) name, description, axis 1, axis 2, origin, scale, axis 3
        if n >= 6 {
            let way = |v: &Val, or: DVec3| x.way(v).unwrap_or(or);
            let (a1, a2, o, s) = (way(&a[n - 5], DVec3::X), way(&a[n - 4], DVec3::Y), x.point(&a[n - 3])?, a[n - 2].num().unwrap_or(1.0));
            let a3 = x.way(&a[n - 1]).unwrap_or(a1.cross(a2));
            return Ok(Tr { m: DMat3::from_cols(a1, a2, a3), s, t: o });
        }
    }
    Ok(frame_tr(&Frame::WORLD, &x.frame(&Val::Ref(id))?))
}

impl Solid {
    pub fn read_step<R: std::io::Read>(r: &mut R) -> Result<Vec<Solid>, Error> {
        let mut b = vec![];
        r.read_to_end(&mut b).map_err(Error::Io)?;
        read(&b).map_err(Error::Validation)
    }
    pub fn write_step<'a, W: std::io::Write>(solids: impl IntoIterator<Item = &'a Solid>, w: &mut W) -> Result<(), Error> {
        let v: Vec<&Solid> = solids.into_iter().collect();
        w.write_all(write(&v).as_bytes()).map_err(Error::Io)
    }
}
