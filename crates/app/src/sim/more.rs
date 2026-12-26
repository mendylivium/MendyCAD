//! Drop tests, air that blows past, and shapes made lighter.

use super::{Ask, Field, Found, Outcome, limit, num};
use crate::state::Cad;
use mendy_document::DVec3;
use mendy_document::simulation::{StudyKind, Toward, Way};
use mendy_fea::{Answer, Mesh, Model, Shape, mises};
use std::collections::HashMap;

/// Triangles that are shown in place of the mesh: the shape that is left, or
/// the faces in the wind with the pressure at their corners.
#[derive(Default)]
pub struct Drawn {
    pub triangles: Vec<[DVec3; 3]>,
    pub normals: Vec<[DVec3; 3]>,
    pub values: Vec<[f64; 3]>,
    /// The ways of the air, and how fast it is along them, m/s.
    pub lines: Vec<Vec<(DVec3, f64)>>,
}

pub fn direction(w: Way) -> DVec3 {
    w.toward.vector().unwrap_or(DVec3::Y) * if w.reverse { -1.0 } else { 1.0 }
}

pub fn words(w: Way) -> &'static str {
    match (w.toward, w.reverse) {
        (Toward::X, false) => "+X",
        (Toward::X, true) => "-X",
        (Toward::Z, false) => "+Z",
        (Toward::Z, true) => "-Z",
        (_, false) => "+Y",
        (_, true) => "-Y",
    }
}

/// Corners in one place, of triangles that hardly turn, look one way.
fn smooth(triangles: &[[DVec3; 3]], values: Option<&[f64]>) -> (Vec<[DVec3; 3]>, Vec<[f64; 3]>) {
    let key = |p: DVec3| (p * 1e4).round().to_array().map(|x| x as i64);
    let up: Vec<DVec3> = triangles.iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0])).collect();
    let mut at: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    triangles.iter().enumerate().for_each(|(i, t)| t.iter().for_each(|p| at.entry(key(*p)).or_default().push(i as u32)));
    let mut normals = vec![];
    let mut out = vec![];
    for (i, t) in triangles.iter().enumerate() {
        let me = up[i].normalize_or_zero();
        let mut v = [0.0; 3];
        normals.push(std::array::from_fn(|k| {
            let near = at[&key(t[k])].iter().map(|j| *j as usize).filter(|j| up[*j].normalize_or_zero().dot(me) > 0.7);
            let (mut n, mut s, mut w) = (DVec3::ZERO, 0.0, 0.0);
            for j in near {
                let a = up[j].length();
                n += up[j];
                s += values.map_or(0.0, |v| v[j]) * a;
                w += a;
            }
            v[k] = if w > 0.0 { s / w } else { 0.0 };
            n.normalize_or(me)
        }));
        out.push(v);
    }
    (normals, out)
}

/// What a study of this kind found; None for the other kinds.
pub(super) type Got = (Found, Vec<String>, Vec<String>);

/// How the air goes past all bodies together.
pub(super) fn air(a: &Ask, tell: &dyn Fn(&str, f64) -> bool) -> Result<Got, String> {
    let w = a.study.air;
    let mut all = Shape::default();
    for (_, s) in &a.shapes {
        all.triangles.extend(&s.triangles);
        all.face.extend(&s.face);
    }
    let web = cfg!(target_arch = "wasm32");
    // Across the wind; a cell is as large as was asked for.
    let (lo, hi) = all.triangles.iter().flatten().fold((DVec3::MAX, DVec3::MIN), |s, p| (s.0.min(*p), s.1.max(*p)));
    let square = DVec3::ONE - direction(w.way).abs();
    let across = a.study.size.map_or(16.0 * a.study.fine, |s| ((hi - lo) * square).max_element() / s);
    let how = mendy_fea::Flow {
        wind: direction(w.way) * w.speed * 1000.0,
        density: if w.water { 1e-9 } else { 1.2e-12 },
        viscosity: if w.water { 1.0 } else { 15.0 },
        across: across.clamp(6.0, 60.0),
        most: if web { 80_000 } else { (700_000.0 * (across / 16.0).powi(3)).clamp(200_000.0, 4_000_000.0) as usize },
        times: 2.5,
    };
    let b = mendy_fea::flow(&all, &how, tell)?;
    let along = b.force.dot(direction(w.way));
    let side = (b.force - direction(w.way) * along).length();
    let mut says = vec![format!("The {} pushes with {} N at {} m/s.", if w.water { "water" } else { "air" }, num(along), num(w.speed)), format!("Drag coefficient: {} over {} cm² seen from the front", num((b.drag * 1000.0).round() / 1000.0), num((b.area / 100.0 * 100.0).round() / 100.0))];
    if side > 0.05 * along.abs() {
        says.push(format!("Sideways and up or down: {} N ({}, {}, {})", num(side), num(b.force.x), num(b.force.y), num(b.force.z)));
    }
    let hp = along * w.speed;
    says.push(format!("To go that fast through it takes {} W.", num(hp)));
    let mut notes = vec![format!("{} cells of {} mm, {} steps", b.cells, num(b.cell), b.steps), format!("Reynolds number {}", num(b.reynolds))];
    if b.swing > 0.1 {
        notes.push(format!("The push swings by about {} % as the air breaks away in turns.", (b.swing * 100.0).round()));
    }
    notes.push("Drag is within about 10 to 20 % for parts with edges. Smooth, round shapes in fast air are less exact: make the mesh finer and compare.".into());
    let (normals, values) = smooth(&all.triangles, Some(&b.pressure.iter().map(|p| p * 1e6).collect::<Vec<_>>()));
    let lines = b.lines.iter().map(|l| l.iter().map(|(p, v)| (*p, v / 1000.0)).collect()).collect();
    Ok((Found::Air(Drawn { triangles: all.triangles, normals, values, lines }, b), says, notes))
}

/// It falls and hits a hard floor.
pub(super) fn drop(a: &Ask, m: &Model, meshes: &[(usize, Mesh)], tell: &dyn Fn(&str, f64) -> bool) -> Result<Got, String> {
    let d = a.study.drop;
    let g = 9806.65;
    let speed = if d.by_speed { d.speed * 1000.0 } else { mendy_fea::speed_after(d.height, g) };
    if speed <= 0.0 {
        return Err("Set a height to fall from.".into());
    }
    let nodes: Vec<Mesh> = meshes.iter().map(|m| m.1.clone()).collect();
    let most = mendy_fea::steps_for(&nodes) / if cfg!(target_arch = "wasm32") { 8 } else { 1 };
    let f = mendy_fea::fall(m, &mendy_fea::Fall { up: -direction(d.way), speed, gravity: g, most }, tell)?;
    // The worst place of all the time, against what it bears.
    let mut worst = (0.0f64, 0, 0);
    let mut high = 0.0f64;
    for (b, v) in f.worst.iter().enumerate() {
        let k = &a.mats[b];
        for (i, s) in v.iter().enumerate() {
            high = high.max(*s);
            let part = s / limit(k, &[0.0; 6]).0.max(1e-9);
            if part > worst.0 {
                worst = (part, b, i);
            }
        }
    }
    let p = meshes[worst.1].1.nodes[worst.2];
    let brittle = a.mats[worst.1].yields <= 0.0;
    let at = format!("at ({}, {}, {}){}", num(p.x), num(p.y), num(p.z), if meshes.len() > 1 { format!(", in {}", a.names[worst.1]) } else { String::new() });
    let peak = f.push.iter().map(|p| p.1).fold(0.0, f64::max);
    let mut says = vec![
        if worst.0 < 1.0 {
            format!("It survives: the stress stays at {} % of what the material bears.", (worst.0 * 100.0).round())
        } else {
            format!("It does not survive unhurt: the stress reaches {} times what the material bears, so it {} there.", num(worst.0), if brittle { "cracks" } else { "dents or tears" })
        },
        format!("Highest stress (von Mises): {} MPa {at}", num(high)),
        format!("It hits the floor at {} m/s, which pushes with up to {}.", num(speed / 1000.0), super::force(peak)),
    ];
    let mut notes = vec![format!("{} steps", f.steps)];
    match f.touched {
        Some(t) => says.push(format!("It touches the floor for {} ms and goes up again at {} m/s.", num(t * 1e3), num(f.back.max(0.0) / 1000.0))),
        None => notes.push("It was still on the floor when the calculation ended: the stress may rise further. Use a coarser mesh to look at a longer time.".into()),
    }
    notes.push("The floor is hard and does not give, and the material springs back as if it never yielded: a softer floor or a dent makes the real stress lower.".into());
    let r = Answer { moves: f.moves, stress: f.stress, ..Default::default() };
    Ok((Found::Drop(r, f.worst), says, notes))
}

/// As stiff as it can be with less material.
pub(super) fn lighter(a: &Ask, m: &Model, tell: &dyn Fn(&str, f64) -> bool) -> Result<Got, String> {
    let t = a.study.lighter;
    let nodes = || m.bodies.iter().flat_map(|b| &b.0.nodes);
    let mid = (nodes().copied().fold(DVec3::MAX, DVec3::min) + nodes().copied().fold(DVec3::MIN, DVec3::max)) / 2.0;
    let alike = [DVec3::X, DVec3::Y, DVec3::Z].into_iter().zip(t.alike).filter(|x| x.1).map(|x| (mid, x.0)).collect();
    let still = a.items.iter().filter(|i| i.0.what.keeps()).flat_map(|i| i.1.clone()).collect();
    let l = mendy_fea::lighten(m, &mendy_fea::Lighten { keep: t.keep.clamp(0.02, 1.0), still, thick: t.thick.max(0.0), alike, turns: 40 }, tell)?;
    let mass: f64 = m.bodies.iter().map(|(x, k)| x.volume() * k.map_or(0.0, |k| k.density)).sum::<f64>() * 1e6;
    let mut worst = f64::MAX;
    for (b, s) in l.stress.iter().enumerate() {
        for s in s {
            let v = mises(s);
            if v > 0.0 {
                worst = worst.min(super::safety(&a.mats[b], s));
            }
        }
    }
    let says = vec![
        format!("{} % of the material is enough: {} g instead of {} g.", (l.left * 100.0).round(), num(mass * l.left), num(mass)),
        format!("It gives way {} times as far as the full part.", num((l.softer * 100.0).round() / 100.0)),
        if worst >= 1.0 { format!("It still holds: lowest factor of safety about {}.", num(worst)) } else { format!("It no longer holds: factor of safety about {}. Keep more of the material.", num(worst)) },
    ];
    let notes = vec!["Use the shape as a guide: save it as STL to print it or to model over it, then run a static study of the finished part.".into()];
    let (normals, values) = smooth(&l.shape, None);
    Ok((Found::Light(Drawn { triangles: l.shape, normals, values, lines: vec![] }, Answer { moves: l.moves, stress: l.stress, ..Default::default() }), says, notes))
}

/// Of a kind that has a mesh of its own instead of one of elements.
pub fn meshless(k: StudyKind) -> bool {
    k == StudyKind::Airflow
}

/// The triangles a field is shown on, if not on the mesh.
pub fn drawn(o: &Outcome, f: Field) -> Option<&Drawn> {
    match (&o.found, f) {
        (Found::Air(d, _), Field::Press | Field::Wind) | (Found::Light(d, _), Field::Shape) => Some(d),
        _ => None,
    }
}

/// Lowest and highest of what colors them.
pub fn range(d: &Drawn, f: Field) -> Option<(f64, f64)> {
    let all: Box<dyn Iterator<Item = f64>> = match f {
        Field::Press => Box::new(d.values.iter().flatten().copied()),
        Field::Wind => Box::new(d.lines.iter().flatten().map(|p| p.1)),
        _ => return None,
    };
    let r = all.fold((f64::MAX, f64::MIN), |s, x| (s.0.min(x), s.1.max(x)));
    (r.0 <= r.1).then_some(r)
}

/// The shape that is left, as a file.
pub fn save_shape(cad: &mut Cad) {
    let Some(o) = cad.sim.outcome.clone() else { return };
    let Found::Light(d, _) = &o.found else { return };
    let name = format!("{} {}", if cad.in_assembly() { "Assembly".into() } else { cad.doc.name.clone() }, o.study.name);
    let bytes = stl(&d.triangles);
    #[cfg(target_arch = "wasm32")]
    crate::platform::download(&format!("{name}.stl"), &bytes);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(p) = crate::platform::save_path("STL", "stl", &name) else { return };
        match crate::platform::write_atomic(&p, &bytes) {
            Ok(()) => cad.set_status(&format!("Saved {}", p.display())),
            Err(e) => cad.set_status(&format!("Could not save: {e}")),
        }
    }
}

pub fn stl(t: &[[DVec3; 3]]) -> Vec<u8> {
    let mut out = vec![0u8; 80];
    out.extend((t.len() as u32).to_le_bytes());
    for t in t {
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        for p in [n, t[0], t[1], t[2]] {
            p.as_vec3().to_array().iter().for_each(|x| out.extend(x.to_le_bytes()));
        }
        out.extend([0, 0]);
    }
    out
}
