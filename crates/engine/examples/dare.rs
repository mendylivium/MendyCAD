//! What one kernel can and the other cannot: features of every kind added
//! here and there to real parts.
//! `dare fillet=4,delete=2,shell <seed> <part.mendy>` (or a STEP file of
//! another program, which each kernel reads for itself)
use glam::{DVec2, DVec3};
use mendy_document::extra::*;
use mendy_document::sketch::{EntityKind, Sketch};
use mendy_document::*;

struct Dice(u64);
impl Dice {
    fn n(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) % n.max(1) as u64) as usize
    }
}

macro_rules! tried {
    ($k:expr, $d:expr) => {{
        let t = std::time::Instant::now();
        let o = $k.rebuild($d, None);
        (volume!($k, o), o.faces.len(), said(&o), t.elapsed().as_secs_f64())
    }};
}

macro_rules! volume {
    // (Of a surface this is its area.)
    ($k:expr, $o:expr) => {
        $k.body_props().iter().map(|b| b.volume).sum::<f64>() + $o.bodies.iter().filter(|b| b.surface).map(|b| b.volume).sum::<f64>()
    };
}

fn said(o: &mendy_kernel::BuildOutput) -> String {
    o.errors.iter().map(|e| e.1.to_string().replace('\n', " ")).collect::<Vec<_>>().join(" ; ")
}

/// What only one of the two has, and where: each read by the other kernel.
fn parted(x: &mendy_kernel::Kernel, y: &mendy_kernel_brep::Kernel) -> String {
    let file = |data| {
        let mut d = Document::new("x");
        d.add_feature(FeatureKind::Extra(Extra::Imported { file: "x".into(), data }));
        d
    };
    let (mut p, mut q) = (vec![], vec![]);
    if x.write_step(&mut p).is_err() || y.write_step(&mut q).is_err() {
        return "not written".into();
    }
    let (mut a, mut b) = (mendy_kernel_brep::Kernel::new(), mendy_kernel::Kernel::new());
    let (Ok(p), Ok(q)) = (mendy_kernel_brep::import::read("step", &p), mendy_kernel::import::read("step", &q)) else { return "not read".into() };
    a.rebuild(&file(p.data), None);
    b.rebuild(&file(q.data), None);
    let tell = |v: Vec<(f64, DVec3)>| { let mut v = v; v.sort_by(|a, b| b.0.total_cmp(&a.0)); v.truncate(3); v.iter().map(|(v, c)| format!("{v:.5} at {c:.3}")).collect::<Vec<_>>().join(", ") };
    let ours = y.compare(&a).map_or_else(|e| e, |d| format!("only ours: {} / only theirs: {}", tell(d.added), tell(d.removed)));
    let theirs = x.compare(&b).map_or_else(|e| e, |d| format!("only ours: {} / only theirs: {}", tell(d.removed), tell(d.added)));
    format!("[by ours] {ours} [by theirs] {theirs}")
}

/// The sizes a person would type, near to a part of the model's own.
fn near(x: f64, of: &[f64]) -> f64 {
    of.iter().copied().min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs())).unwrap()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let seed: u64 = a[2].parse().unwrap();
    let name = std::path::Path::new(&a[3]).file_stem().unwrap().to_string_lossy().replace([' ', '|'], "_");
    let file = std::fs::read(&a[3]).unwrap();
    // A file of another program: each kernel has its own reading of it.
    let mut own: Option<mendy_document::import::Blob> = None;
    let d = if a[3].to_lowercase().ends_with(".stp") || a[3].to_lowercase().ends_with(".step") {
        let t = std::time::Instant::now();
        let p = mendy_kernel::import::read("step", &file);
        let (t1, t) = (t.elapsed().as_secs_f64(), std::time::Instant::now());
        let q = mendy_kernel_brep::import::read("step", &file);
        let t2 = t.elapsed().as_secs_f64();
        let told = |p: Result<[usize; 3], &String>, t: f64| p.map_or_else(|e| format!("no: {}", e.replace('\n', " ")), |[b, s, f]| format!("{b} bodies {s} surfaces {f} faces")) + &format!(" {t:.1}s");
        println!("{name}|read|{}|{}", told(p.as_ref().map(|p| [p.bodies, p.surfaces, p.faces]), t1), told(q.as_ref().map(|p| [p.bodies, p.surfaces, p.faces]), t2));
        let (Ok(p), Ok(q)) = (p, q) else { return };
        own = Some(q.data);
        let mut d = Document::new("x");
        d.add_feature(FeatureKind::Extra(Extra::Imported { file: "x".into(), data: p.data }));
        d
    } else {
        let Ok(d) = Document::from_json(&String::from_utf8_lossy(&file)) else { return };
        d
    };
    let mine = |d: &Document| {
        let mut d = d.clone();
        if let Some(b) = &own {
            d.features.iter_mut().for_each(|f| if let FeatureKind::Extra(Extra::Imported { data, .. }) = &mut f.kind { *data = b.clone(); });
        }
        d
    };
    let (mut x, mut y) = (mendy_kernel::Kernel::new(), mendy_kernel_brep::Kernel::new());
    // (Built once only: with some parts the one or the other takes long for
    // that alone. TRY=1 tells how long.)
    let t = std::time::Instant::now();
    // (OWN=1: by ours alone, for parts the other one needs minutes for.)
    let alone = std::env::var_os("OWN").is_some();
    let o = if alone { y.rebuild(&mine(&d), None) } else { x.rebuild(&d, None) };
    let mut was = (if alone { 0.0 } else { volume!(x, o) }, o.faces.len(), said(&o), t.elapsed().as_secs_f64());
    let his = tried!(y, &mine(&d));
    if alone { was.0 = his.0; }
    if std::env::var_os("TRY").is_some() { eprintln!("BASE {name}: occt {:.1}s, ours {:.1}s", was.3, his.3); }
    if own.is_some() { println!("{name}|size|{:.6}|{:.6}|{:.1e}", was.0, his.0, (his.0 / was.0 - 1.0).abs()); }
    if own.is_some() {
        let mid = |v: Vec<(DVec3, f64)>| v.iter().map(|x| x.0 * x.1).sum::<DVec3>() / v.iter().map(|x| x.1).sum::<f64>();
        let p = mid(x.body_props().iter().map(|b| (b.center, b.volume)).collect());
        let q = mid(y.body_props().iter().map(|b| (b.center, b.volume)).collect());
        if p.distance(q) > 1e-3 { println!("{name}|-|-|elsewhere: {p:.3} and {q:.3}"); }
    }
    if !was.2.is_empty() || !his.2.is_empty() || o.edges.is_empty() || (was.0 - his.0).abs() > 1e-3 * was.0.abs() {
        println!("{name}|-|-|not looked at: {} {} {:.4} {:.4}", was.2, his.2, was.0, his.0);
        if let Some(to) = std::env::var_os("SAVE") {
            let to = to.to_string_lossy();
            for (n, f) in [("a", x.export_step(std::path::Path::new(&format!("{to}_base_a.step")))), ("b", y.export_step(std::path::Path::new(&format!("{to}_base_b.step"))))] { f.unwrap_or_else(|e| println!("{n}: {e}")); }
        }
        return;
    }
    let mut dice = Dice(seed * 7919 + name.len() as u64 * 31 + o.edges.len() as u64);
    let all: Vec<DVec3> = o.edges.iter().flat_map(|e| e.points.iter().copied()).collect();
    let (lo, hi) = all.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)));
    let (size, mid) = ((hi - lo).length(), (lo + hi) / 2.0);
    let flat: Vec<usize> = (0..o.faces.len()).filter(|i| o.faces[*i].planar).collect();
    let round: Vec<usize> = (0..o.edges.len()).filter(|i| { let e = &o.edges[*i].points; e.len() > 8 && e[0].distance(e[e.len() - 1]) < 1e-6 }).collect();
    let tools: Vec<FeatureId> = d.features.iter().filter(|f| f.kind.is_tool_feature() && !f.suppressed).map(|f| f.id).collect();
    const SMALL: [f64; 9] = [0.1, 0.2, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0, 20.0];
    const AXES: [StdAxis; 3] = [StdAxis::X, StdAxis::Y, StdAxis::Z];
    const PLANES: [StdPlane; 3] = [StdPlane::Front, StdPlane::Top, StdPlane::Right];
    for (kind, n) in a[1].split(',').map(|k| k.split_once('=').unwrap_or((k, "1"))) {
        for _ in 0..n.parse::<usize>().unwrap() {
            let mut c = d.clone();
            let i = dice.n(o.faces.len());
            let f = &o.faces[i];
            let fr = f.face_ref();
            let w = f.area.abs().sqrt();
            let one = dice.n(3);
            let (pick, turn) = (dice.n(1 << 30), dice.n(8) as f64 * 15.0);
            let e = o.edges[pick % o.edges.len()].edge_ref();
            let at = |f: &mendy_kernel::FaceInfo| format!("{:.4} n {:.2} r {:.3}", f.center, f.normal, f.radius.unwrap_or(0.0));
            let plane = (!flat.is_empty()).then(|| &o.faces[flat[pick % flat.len().max(1)]]);
            // A shape drawn on a flat face of the body.
            let drawn = |c: &mut Document, f: &mendy_kernel::FaceInfo, r: f64| -> FeatureId {
                let (fr, mut s) = (f.frame(), Sketch::new());
                let v = f.center - fr.origin;
                let m = DVec2::new(v.dot(fr.x), v.dot(fr.y));
                if one == 0 {
                    let p = s.add_point(m);
                    s.add_entity(EntityKind::Circle { center: p, radius: r }, false);
                } else {
                    let n = if one == 1 { 4 } else { 6 };
                    let p: Vec<_> = (0..n).map(|i| s.add_point(m + DVec2::from_angle((turn + 360.0 / n as f64 * i as f64).to_radians()) * r)).collect();
                    (0..n).for_each(|i| { s.add_line(p[i], p[(i + 1) % n], false); });
                }
                c.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(f.face_ref()), sketch: s })
            };
            let what = match kind {
                "fillet" | "chamfer" => {
                    let r = [0.2, 0.5, 1.0, 2.0][dice.n(4)];
                    c.add_feature(if kind == "fillet" { FeatureKind::Fillet { edges: vec![e], faces: vec![], radius: r, more: Default::default() } } else { FeatureKind::Chamfer { distance: r, edges: vec![e], faces: vec![], more: Default::default() } });
                    format!("{r} at {:.4}", e.mid)
                }
                "round" | "bevel" => {
                    let r = near(w * 0.03, &SMALL);
                    c.add_feature(if kind == "round" { FeatureKind::Fillet { edges: vec![], faces: vec![fr], radius: r, more: Default::default() } } else { FeatureKind::Chamfer { distance: r, edges: vec![], faces: vec![fr], more: Default::default() } });
                    format!("{r} of {}", at(f))
                }
                "delete" => {
                    c.add_feature(FeatureKind::Extra(Extra::DeleteFace { faces: vec![fr], patch: true }));
                    at(f)
                }
                "shell" => {
                    let t = near(size * 0.01, &SMALL);
                    c.add_feature(FeatureKind::Shell { thickness: t, faces: vec![fr], outward: one == 0, thick: vec![] });
                    format!("{t} out {} open {} area {:.4}", one == 0, at(f), f.area)
                }
                "draft" => {
                    let Some(p) = plane else { continue };
                    // A face that stands on it.
                    let Some(g) = o.faces.iter().cycle().skip(i).take(o.faces.len()).find(|g| if g.planar { g.normal.dot(p.normal).abs() < 0.2 } else { g.axis.is_some_and(|a| a.1.normalize_or_zero().dot(p.normal).abs() > 0.99) }) else { continue };
                    c.add_feature(FeatureKind::Extra(Extra::Draft { neutral: Some(PlaneRef::Face(p.face_ref())), faces: vec![g.face_ref()], angle_deg: 3.0, reverse: one == 0, how: Default::default() }));
                    format!("{} from {}", at(g), at(p))
                }
                "offset" | "slide" | "turn" => {
                    let t = near(w * 0.03, &SMALL);
                    let (how, delta) = match kind { "offset" => (FaceMove::Offset, DVec3::ZERO), "slide" => (FaceMove::Translate, [DVec3::X, DVec3::Y, DVec3::Z][one] * t), _ => (FaceMove::Rotate, DVec3::ZERO) };
                    c.add_feature(FeatureKind::Extra(Extra::MoveFace { faces: vec![fr], how, distance: t, reverse: pick % 2 == 0, delta, axis: Some(AxisRef::Edge(e)), angle_deg: 2.0 }));
                    { let q = &o.edges[pick % o.edges.len()].points; let ends = if kind == "turn" { format!(" ({:.3} to {:.3}, {} points)", q[0], q[q.len() - 1], q.len()) } else { String::new() }; format!("{t} rev {} axis {one} {:.3}{ends} of {}", pick % 2 == 0, e.mid, at(f)) }
                }
                "dome" => {
                    let Some(p) = plane else { continue };
                    let t = near(p.area.abs().sqrt() * 0.15, &SMALL);
                    c.add_feature(FeatureKind::Extra(Extra::Dome { faces: vec![p.face_ref()], height: t, reverse: one == 0, elliptical: one == 1 }));
                    format!("{t} {one} on {}", at(p))
                }
                "cut" | "through" | "boss" => {
                    let Some(p) = plane else { continue };
                    let r = near(p.area.abs().sqrt() * 0.4, &SMALL);
                    let sketch = drawn(&mut c, p, r);
                    let params = ExtrudeParams { end: if kind == "through" { EndCondition::ThroughAll } else { EndCondition::Blind }, depth: near(size * 0.08, &SMALL), draft_deg: if pick % 3 == 0 { 5.0 } else { 0.0 }, ..Default::default() };
                    c.add_feature(FeatureKind::Extrude { sketch, cut: kind != "boss", params });
                    format!("{one} r {r} turned {turn} drafted {} on {}", pick % 3 == 0, at(p))
                }
                "hole" => {
                    let Some(p) = plane else { continue };
                    let (fr, mut s) = (p.frame(), Sketch::new());
                    let v = p.center - fr.origin;
                    let q = s.add_point(DVec2::new(v.dot(fr.x), v.dot(fr.y)));
                    s.add_entity(EntityKind::Point { p: q }, false);
                    let sketch = c.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(p.face_ref()), sketch: s });
                    let r = near(size * 0.04, &SMALL);
                    c.add_feature(FeatureKind::Hole { sketch, params: HoleParams { kind: [HoleType::Simple, HoleType::Counterbore, HoleType::Countersink][one], diameter: r, depth: r * 3.0, through_all: pick % 2 == 0, cbore_diameter: r * 1.8, cbore_depth: r, csk_diameter: r * 2.0, csk_angle_deg: 90.0, drill_tip: true, ..Default::default() } });
                    format!("{one} d {r} on {}", at(p))
                }
                "split" => {
                    let off = [mid.z, mid.y, mid.x][one] + size * 0.013;
                    let base = c.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(PLANES[one]), offset: off, flip: false });
                    c.add_feature(FeatureKind::Split { tool: SplitTool::Plane(PlaneRef::Feature(base)), remove: vec![0], marks: vec![] });
                    format!("{one} at {off:.3}")
                }
                "scale" => {
                    c.add_feature(FeatureKind::Extra(Extra::Scale { bodies: vec![], factor: 1.1, about_center: true, each: (one > 0).then_some([1.0, 1.2, 0.9]) }));
                    format!("{one}")
                }
                "flex" => {
                    let kind = [FlexKind::Bending, FlexKind::Twisting, FlexKind::Tapering, FlexKind::Stretching][pick % 4];
                    let Extra::Flex { bodies, axis, turn_deg, trim1, trim2, shift, hold, reverse, .. } = ExtraKind::Flex.draft() else { continue };
                    c.add_feature(FeatureKind::Extra(Extra::Flex { bodies, kind, angle_deg: 20.0, factor: 0.1, distance: size * 0.05, axis, turn_deg, trim1, trim2, shift, hold, reverse }));
                    format!("{kind:?}")
                }
                "thread" => {
                    if round.is_empty() { continue; }
                    let e = o.edges[round[pick % round.len()]].edge_ref();
                    let r = e.mid.distance(e.a) / 2.0;
                    let pitch = near(r * 0.25, &SMALL);
                    c.add_feature(FeatureKind::Extra(Extra::Thread { edge: Some(e), pitch, length: pitch * 5.0, reverse: one == 0, left_hand: false, how: Default::default() }));
                    format!("p {pitch} at {:.4}", e.mid)
                }
                "splitline" => {
                    let Some(p) = plane else { continue };
                    let sketch = drawn(&mut c, p, near(p.area.abs().sqrt() * 0.4, &SMALL));
                    c.add_feature(FeatureKind::Extra(Extra::SplitLine { sketch, faces: vec![p.face_ref()] }));
                    at(p)
                }
                "mirror" | "line" | "ring" => {
                    if tools.is_empty() { continue; }
                    let features = vec![tools[pick % tools.len()]];
                    let more = Default::default();
                    c.add_feature(match kind {
                        "mirror" => FeatureKind::Mirror { features, plane: PlaneRef::Std(PLANES[one]), alone: false, bodies: vec![], more: Default::default() },
                        "line" => FeatureKind::LinearPattern { features, dir: AxisRef::Std(AXES[one]), reverse: turn > 50.0, spacing: near(size * 0.05, &SMALL), count: 3, dir2: None, more },
                        _ => FeatureKind::CircularPattern { features, axis: AxisRef::Std(AXES[one]), reverse: false, angle_deg: 360.0, count: 5, equal_spacing: true, more },
                    });
                    format!("{one} of {}", d.features.iter().find(|f| f.id == tools[pick % tools.len()]).unwrap().name)
                }
                "wrap" => {
                    // On a cylinder or cone that lies along an axis.
                    let Some(g) = o.faces.iter().cycle().skip(i).take(o.faces.len()).find(|g| g.radius.is_some() && g.axis.is_some()) else { continue };
                    let a = g.axis.unwrap().1.normalize_or_zero();
                    let Some(p) = PLANES.iter().cycle().skip(one).take(3).find(|p| p.frame().normal().dot(a).abs() < 1e-6) else { continue };
                    let (fr, mut s) = (p.frame(), Sketch::new());
                    let v = g.center - fr.origin;
                    let (m, r) = (DVec2::new(v.dot(fr.x), v.dot(fr.y)), near(g.radius.unwrap() * 0.3, &SMALL));
                    if one == 0 {
                        let q = s.add_point(m);
                        s.add_entity(EntityKind::Circle { center: q, radius: r }, false);
                    } else {
                        let q: Vec<_> = (0..4).map(|i| s.add_point(m + DVec2::from_angle((turn + 90.0 * i as f64).to_radians()) * r)).collect();
                        (0..4).for_each(|i| { s.add_line(q[i], q[(i + 1) % 4], false); });
                    }
                    let sketch = c.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(*p), sketch: s });
                    let t = near(g.radius.unwrap() * 0.05, &SMALL);
                    c.add_feature(FeatureKind::Extra(Extra::Wrap { sketch, face: Some(g.face_ref()), thickness: t, deboss: pick % 2 == 0, scribe: false }));
                    format!("{one} r {r} t {t} sunk {} {p:?} on {}", pick % 2 == 0, at(g))
                }
                "mboss" | "hook" | "vent" | "lip" | "cap" | "fill" => {
                    let Some(p) = plane else { continue };
                    let (face, w) = (Some(p.face_ref()), p.area.abs().sqrt());
                    let u = near(w * 0.1, &SMALL);
                    c.add_feature(FeatureKind::Extra(match kind {
                        "mboss" => Extra::MountingBoss { face, at: p.center, diameter: u * 2.0, height: u * 3.0, hole: u, hole_depth: u * 2.0, fins: [0.0, 3.0, 4.0][one], fin_length: u, fin_height: u * 2.0, fin_thickness: u * 0.4 },
                        "hook" => Extra::SnapHook { face, at: p.center, angle_deg: turn, height: u * 4.0, thickness: u * 0.5, width: u, overhang: u * 0.4, lip: u * 0.3 },
                        "vent" => Extra::Vent { face, at: p.center, angle_deg: turn, width: u * 5.0, length: u * 4.0, slot: u * 0.6, rib: u * 0.5, depth: u },
                        "lip" => Extra::LipGroove { face, lip: one == 0, height: u, width: u * 0.5, clearance: u * 0.05 },
                        "cap" => Extra::EndCap { face, thickness: u, inset: if one == 0 { 0.0 } else { u * 0.2 }, inward: one == 2, how: Default::default() },
                        _ => Extra::FillPattern { face, sketch: FeatureId(0), features: vec![], create: true, shape: [SeedShape::Circle, SeedShape::Square, SeedShape::Polygon][one], size: u, sides: 6.0, through: pick % 2 == 0, depth: u, reverse: false, layout: [FillLayout::Perforation, FillLayout::Circular, FillLayout::Square, FillLayout::Polygon][pick / 8 % 4], spacing: u * 2.0, loop_spacing: u * 2.0, stagger_deg: 60.0, angle_deg: turn, margin: u * 0.5 },
                    }));
                    format!("{one} u {u} turned {turn} on {}", at(p))
                }
                "gusset" => {
                    let Some(p) = plane else { continue };
                    let Some(g) = flat.iter().map(|i| &o.faces[*i]).find(|g| g.normal.dot(p.normal).abs() < 0.1 && g.edges.iter().any(|e| p.edges.contains(e))) else { continue };
                    let u = near(p.area.abs().sqrt() * 0.2, &SMALL);
                    c.add_feature(FeatureKind::Extra(Extra::Gusset { faces: [Some(p.face_ref()), Some(g.face_ref())], d1: u, d2: u * 1.5, thickness: u * 0.3, how: Default::default() }));
                    format!("{u} between {} and {}", at(p), at(g))
                }
                "skin" | "thick" | "thickcut" | "ruled" | "replace" | "surfcut" => {
                    let t = near(w * 0.04, &SMALL);
                    let mut s = Surf::new(if kind == "ruled" { SurfOp::Ruled } else { SurfOp::Offset });
                    if kind == "ruled" { s.edges = vec![e] } else { s.faces = vec![fr] }
                    (s.value, s.flip, s.mode) = (t, one == 0, (one % 2) as u32);
                    c.add_feature(FeatureKind::Extra(Extra::Surf(s)));
                    if kind != "skin" && kind != "ruled" {
                        let b = x.rebuild(&c, None);
                        let Some(b) = b.bodies.iter().find(|b| b.surface) else { continue };
                        let m = BodyMark { center: b.center, volume: b.volume, surface: true };
                        c.add_feature(FeatureKind::Extra(match kind {
                            "thick" => Extra::Thicken { bodies: vec![m], thickness: t * 0.5, reverse: pick % 2 == 0, both: pick % 3 == 0 },
                            "thickcut" => Extra::Surf(Surf { bodies: vec![m], value: t * 1.5, option: true, ..Surf::new(SurfOp::ThickenCut) }),
                            "replace" => Extra::Surf(Surf { faces: vec![fr], tools: vec![m], ..Surf::new(SurfOp::ReplaceFace) }),
                            _ => Extra::Surf(Surf { tools: vec![m], flip: pick % 2 == 0, ..Surf::new(SurfOp::CutWith) }),
                        }));
                    }
                    format!("{t} {one} {} of {} edge {:.3}", pick % 6, at(f), e.mid)
                }
                "indent" | "common" | "minus" | "plus" => {
                    // A second body that stands on a face and goes into it.
                    let Some(p) = plane else { continue };
                    let u = near(p.area.abs().sqrt() * 0.3, &SMALL);
                    let sketch = drawn(&mut c, p, u);
                    let before = x.rebuild(&c, None).bodies;
                    c.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: u * 2.0, dir2: Some((EndCondition::Blind, u * 0.5)), merge: false, ..Default::default() } });
                    let b = x.rebuild(&c, None);
                    let mark = |b: &mendy_kernel::BodyInfo| BodyMark { center: b.center, volume: b.volume, surface: false };
                    let (Some(n), Some(t)) = (b.bodies.iter().position(|b| !before.iter().any(|a| a.center.distance(b.center) < 1e-6)), before.get(p.solid)) else { continue };
                    let Some(top) = b.faces.iter().find(|f| f.solid == n && f.planar && f.normal.dot(p.normal) < -0.99) else { continue };
                    c.add_feature(FeatureKind::Extra(match kind {
                        "indent" => Extra::Indent { target: Some(mark(t)), faces: vec![top.face_ref()], keep: true, cut: pick % 4 == 0, thickness: u * 0.1, clearance: if pick % 3 == 0 { u * 0.02 } else { 0.0 } },
                        _ => Extra::Combine { target: Some(mark(t)), tools: vec![mark(&b.bodies[n])], op: match kind { "common" => CombineOp::Common, "minus" => CombineOp::Subtract, _ => CombineOp::Add } },
                    }));
                    format!("{one} {u} turned {turn} cut {} on {}", pick % 4 == 0, at(p))
                }
                "upto" | "thin" | "middle" | "revolve" | "turncut" => {
                    let Some(p) = plane else { continue };
                    let u = near(p.area.abs().sqrt() * 0.15, &SMALL);
                    let sketch = drawn(&mut c, p, u);
                    let mut params = ExtrudeParams { depth: u * 2.0, ..Default::default() };
                    let mut cut = pick % 2 == 0;
                    match kind {
                        "upto" => {
                            // To a face that looks at it, or away.
                            let Some(g) = flat.iter().cycle().skip(dice.n(flat.len())).take(flat.len()).map(|i| &o.faces[*i]).find(|g| g.normal.dot(p.normal).abs() > 0.3 && (g.center - p.center).dot(p.normal).abs() > 1e-3) else { continue };
                            cut = (g.center - p.center).dot(p.normal) < 0.0;
                            (params.end, params.up_to) = (EndCondition::UpToSurface, Some(UpTo::Surface(PlaneRef::Face(g.face_ref()))));
                        }
                        "thin" => params.thin = Some(Thin { thickness: u * 0.2, mid_plane: one == 0, reverse: pick % 3 == 0 }),
                        "middle" => (params.end, params.start_offset) = (EndCondition::MidPlane, if pick % 3 == 0 { u } else { 0.0 }),
                        _ => {}
                    }
                    c.add_feature(if matches!(kind, "revolve" | "turncut") {
                        let Some(g) = p.edges.iter().map(|i| &o.edges[*i]).find(|e| e.points.len() == 2) else { continue };
                        FeatureKind::Revolve { sketch, cut: kind == "turncut", angle_deg: [90.0, 200.0, 360.0][pick % 3], axis: None, reverse: pick % 2 == 0, mid_plane: false, edge_axis: Some(AxisRef::Edge(g.edge_ref())), more: Default::default() }
                    } else {
                        FeatureKind::Extrude { sketch, cut, params }
                    });
                    format!("{one} {u} turned {turn} pick {} on {}", pick % 6, at(p))
                }
                "deform" => {
                    let r = near(size * 0.15, &[1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0]);
                    let p = f.edges.first().map_or(f.center, |i| { let q = &o.edges[*i].points; q[q.len() / 2] });
                    c.add_feature(FeatureKind::Extra(Extra::Deform { kind: DeformKind::Point, bodies: vec![], point: Some(PointRef::At(p)), face: Some(fr), dir: None, distance: r * 0.2, radius: r, reverse: one == 0, stiffness: Default::default(), from: vec![], to: vec![] }));
                    format!("{r} rev {} at {p:.3} on {}", one == 0, at(f))
                }
                "freeform" => {
                    let t = near(w * 0.05, &SMALL);
                    c.add_feature(FeatureKind::Extra(Extra::Surf(Surf { faces: vec![fr], bumps: vec![[50.0, 50.0, t, 0.0]], flip: one == 0, ..Surf::new(SurfOp::Freeform) })));
                    format!("{t} rev {} of {}", one == 0, at(f))
                }
                "sweep" | "sweepcut" | "loft" | "loftcut" => {
                    let Some(p) = plane else { continue };
                    let u = near(p.area.abs().sqrt() * 0.2, &SMALL);
                    let cut = kind.ends_with("cut");
                    let first = drawn(&mut c, p, u);
                    if kind.starts_with("loft") {
                        let plane = c.add_feature(FeatureKind::RefPlane { base: PlaneRef::Face(p.face_ref()), offset: u * 2.5, flip: cut });
                        // Another shape, turned and smaller, beside its middle.
                        let Some(fr) = x.rebuild(&c, None).frames.get(&plane).copied() else { continue };
                        let n = fr.x.cross(fr.y);
                        let mut s = Sketch::new();
                        let v = p.center - n * (p.center - fr.origin).dot(n) - fr.origin;
                        let m = DVec2::new(v.dot(fr.x), v.dot(fr.y)) + DVec2::new(u * 0.3, 0.0);
                        if pick % 2 == 0 {
                            let q = s.add_point(m);
                            s.add_entity(EntityKind::Circle { center: q, radius: u * 0.6 }, false);
                        } else {
                            let q: Vec<_> = (0..4).map(|i| s.add_point(m + DVec2::from_angle((turn + 20.0 + 90.0 * i as f64).to_radians()) * u * 0.7)).collect();
                            (0..4).for_each(|i| { s.add_line(q[i], q[(i + 1) % 4], false); });
                        }
                        let second = c.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: s });
                        c.add_feature(FeatureKind::Loft { sketches: vec![first, second], cut, ruled: pick % 3 == 0, more: Default::default() });
                    } else {
                        // Along the normal first, then aside: in a plane that has both.
                        let Some((at, std)) = PLANES.iter().map(|q| (q.frame(), *q)).find(|(g, _)| g.x.cross(g.y).dot(p.normal).abs() < 1e-6) else { continue };
                        let n = at.x.cross(at.y);
                        let off = (p.center - at.origin).dot(n);
                        let plane = c.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(std), offset: off.abs(), flip: off < 0.0 });
                        let Some(at) = x.rebuild(&c, None).frames.get(&plane).copied() else { continue };
                        let to = |v: DVec3| DVec2::new(v.dot(at.x), v.dot(at.y));
                        let (a, way) = (to(p.center - at.origin), to(p.normal) * if cut { -1.0 } else { 1.0 });
                        let side = way.perp();
                        let mut s = Sketch::new();
                        let q = [a, a + way * u * 2.0, a + way * u * 4.0 + side * u * 2.0, a + way * u * 4.0 + side * u * 5.0].map(|p| s.add_point(p));
                        match pick % 3 {
                            0 => { s.add_line(q[0], q[1], false); s.add_line(q[1], q[2], false); }
                            1 => { let c = s.add_point(a + way * u * 2.0 + side * u * 2.0); let e = s.add_point(a + way * u * 4.0 + side * u * 2.0); s.add_line(q[0], q[1], false);
                                let (b, e) = if way.perp_dot(side) > 0.0 { (q[1], e) } else { (e, q[1]) }; s.add_entity(EntityKind::Arc { center: c, start: b, end: e }, false); }
                            _ => { s.add_spline(q.to_vec(), false, false); }
                        }
                        let path = c.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: s });
                        c.add_feature(FeatureKind::Sweep { profile: first, path, cut, more: Default::default() });
                    }
                    format!("{one} {u} turned {turn} pick {} on {}", pick % 6, at(p))
                }
                "rib" => {
                    // A line from one place on it to another, in a plane through both.
                    let std = PLANES[one];
                    let (g, n) = (std.frame(), std.frame().x.cross(std.frame().y));
                    let mut q = None;
                    for _ in 0..200 {
                        let (a, b) = (all[dice.n(all.len())], all[dice.n(all.len())]);
                        if (a - b).dot(n).abs() < 1e-6 && a.distance(b) > size * 0.1 { q = Some((a, b)); break; }
                    }
                    let Some((a, b)) = q else { continue };
                    let off = (a - g.origin).dot(n);
                    let plane = c.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(std), offset: off.abs(), flip: off < 0.0 });
                    let Some(g) = x.rebuild(&c, None).frames.get(&plane).copied() else { continue };
                    let mut s = Sketch::new();
                    let q = [a, b].map(|v| s.add_point(DVec2::new((v - g.origin).dot(g.x), (v - g.origin).dot(g.y))));
                    s.add_line(q[0], q[1], false);
                    let sketch = c.add_feature(FeatureKind::Sketch { plane: PlaneRef::Feature(plane), sketch: s });
                    let t = near(size * 0.02, &SMALL);
                    c.add_feature(FeatureKind::Extra(Extra::Rib { sketch, thickness: t, flip: pick % 2 == 0, how: Default::default() }));
                    format!("{t} flip {} {a:.3} to {b:.3} {std:?}", pick % 2 == 0)
                }
                _ => continue,
            };
            // ONLY=<kinds, by commas>: the others are drawn, not tried.
            if std::env::var("ONLY").is_ok_and(|o| !o.split(',').any(|k| k == kind)) { continue; }
            // TRY=1: each case said before it is tried (to find which never ends).
            if std::env::var_os("TRY").is_some() { eprintln!("TRY {name}|{kind} {what}"); }
            // SKIP=occt or SKIP=ours: that one is not asked (to find which eats the memory).
            let skip = std::env::var("SKIP").unwrap_or_default();
            let none = || (0.0, 0, "skipped".to_string(), 0.0);
            let p = if skip == "occt" { none() } else { tried!(x, &c) };
            let q = if skip == "ours" { none() } else { tried!(y, &mine(&c)) };
            // (A volume that has not changed at all, or jumped, is no success. Twisted
            // or bent about its middle a body keeps it.)
            let good = |r: &(f64, usize, String, f64), was: &(f64, usize, String, f64)| r.2.is_empty() && (kind == "flex" || kind == "splitline" && r.1 > was.1 || (r.0 - was.0).abs() > 1e-9 * was.0.abs()) && r.0 > 0.0;
            let apart = ((p.0 - was.0) - (q.0 - his.0)).abs();
            let say = match (good(&p, &was), good(&q, &his)) {
                (true, true) if apart > 1e-6 * was.0.abs() && apart > 1e-3 * (p.0 - was.0).abs() || apart > 2e-5 * was.0.abs() => "DIFFER",
                (true, true) => "both",
                (true, false) => "ONLY OCCT",
                (false, true) => "only ours",
                _ => "neither",
            };
            // Is it only their sum that is off? Their body, measured by ours.
            let say = if say == "DIFFER" && { let mut p = vec![]; x.write_step(&mut p).is_ok() && mendy_kernel_brep::import::read("step", &p).is_ok_and(|p| {
                let (mut a, mut d) = (mendy_kernel_brep::Kernel::new(), Document::new("x"));
                d.add_feature(FeatureKind::Extra(Extra::Imported { file: "x".into(), data: p.data }));
                let v = tried!(a, &d).0;
                (v - q.0).abs() < 1e-6 * v.abs() || (v - q.0).abs() < 1e-3 * (q.0 - his.0).abs()
            }) } { "their sum" } else { say };
            println!("{name}|{kind} {what}|{say}|{:+.5} {} {} {:.1}s|{:+.5} {} {} {:.1}s", p.0 - was.0, p.1, p.2, p.3, q.0 - his.0, q.1, q.2, q.3);
            // KEEP=<folder>: what ours made, to be looked at by itself.
            if (good(&q, &his) || std::env::var_os("KEEPALL").is_some() && q.2.is_empty()) && let Some(to) = std::env::var_os("KEEP") {
                let mut b = vec![];
                if y.write_step(&mut b).is_ok() { let _ = std::fs::write(std::path::Path::new(&to).join(format!("{name}~{kind}.step")), b); }
            }
            if say == "DIFFER" && std::env::var_os("WHERE").is_some() {
                println!("    {}", parted(&x, &y));
            }
            // Both results as files: SAVE=<how their names begin>.
            if say == "DIFFER" && let Some(to) = std::env::var_os("SAVE") {
                let to = to.to_string_lossy();
                let (mut p, mut q) = (vec![], vec![]);
                if x.write_step(&mut p).is_ok() && y.write_step(&mut q).is_ok() {
                    let _ = (std::fs::write(format!("{to}_{kind}_a.step"), p), std::fs::write(format!("{to}_{kind}_b.step"), q));
                }
            }
        }
    }
}
