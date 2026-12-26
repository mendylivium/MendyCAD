//! What a study found, on the model: colors, the bent shape, the mesh, the
//! arrows of loads and fixtures, and the scale beside it.

use super::{Field, Found, Outcome, num, safety, study};
use crate::state::Cad;
use crate::view::ViewInfo;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::{Color, ColorToComponents, Mesh};
use bevy_egui::egui::{self, Align2, Color32, FontId, Pos2, Stroke, pos2, vec2};
use mendy_document::DVec3;
use mendy_document::simulation::What;

/// The color of a value from 0 (blue) to 1 (red), as such plots have it.
pub fn ramp(t: f64) -> [f32; 3] {
    const C: [[f32; 3]; 9] = [[0.0, 0.0, 0.85], [0.0, 0.4, 1.0], [0.0, 0.8, 1.0], [0.0, 0.85, 0.55], [0.1, 0.85, 0.1], [0.65, 0.9, 0.0], [1.0, 0.9, 0.0], [1.0, 0.5, 0.0], [0.9, 0.0, 0.0]];
    let t = (t.clamp(0.0, 1.0) * 8.0) as f32;
    let i = (t as usize).min(7);
    let f = t - i as f32;
    std::array::from_fn(|k| C[i][k] * (1.0 - f) + C[i + 1][k] * f)
}

/// The value of a field at the nodes, by body.
pub fn values(o: &Outcome, f: Field, mode: usize) -> Option<Vec<Vec<f64>>> {
    let st = |g: &dyn Fn(&[f64; 6]) -> f64| if let Some(a) = o.found.steady() { Some(a.stress.iter().map(|b| b.iter().map(g).collect()).collect()) } else { None };
    let mv = |g: &dyn Fn(&DVec3) -> f64| if let Some(a) = o.found.steady() { Some(a.moves.iter().map(|b| b.iter().map(g).collect()).collect()) } else { None };
    match f {
        Field::Mesh | Field::Press | Field::Wind | Field::Shape => None,
        Field::Peak => if let Found::Drop(_, w) = &o.found { Some(w.clone()) } else { None },
        Field::Mises => st(&mendy_fea::mises),
        Field::First => st(&|s| mendy_fea::principal(s)[0]),
        Field::Third => st(&|s| mendy_fea::principal(s)[2]),
        Field::Moved => mv(&|u| u.length()),
        Field::MovedX => mv(&|u| u.x),
        Field::MovedY => mv(&|u| u.y),
        Field::MovedZ => mv(&|u| u.z),
        Field::Safety => match &o.found {
            Found::Static(a) | Found::Light(_, a) => Some(a.stress.iter().zip(&o.mats).map(|(b, m)| b.iter().map(|s| safety(m, s)).collect()).collect()),
            _ => None,
        },
        // (As powers of ten, which are what spreads evenly.)
        Field::Life => match (&o.found, o.study.fatigue) {
            (Found::Static(a), Some(f)) => Some(a.stress.iter().enumerate().map(|(b, s)| s.iter().map(|s| super::life(&o.mats[b], s, f, o.thick[b]).log10()).collect()).collect()),
            _ => None,
        },
        Field::Mode => match &o.found {
            Found::Modes(m) => Some(m.get(mode)?.shape.iter().map(|b| b.iter().map(|u| u.length()).collect()).collect()),
            _ => None,
        },
        Field::Warm => match &o.found {
            Found::Warm(w) => Some(w.at.clone()),
            _ => None,
        },
        Field::Flow => match &o.found {
            Found::Warm(w) => Some(w.flow.iter().map(|b| b.iter().map(|q| q.length()).collect()).collect()),
            _ => None,
        },
    }
}

/// Is little of it what is bad?
fn low(f: Field) -> bool {
    matches!(f, Field::Safety | Field::Life)
}

fn words(f: Field, x: f64) -> String {
    if f == Field::Life { super::turns(10f64.powf(x) * 1.0000001) } else { num(x) }
}

fn span(f: Field, v: &[Vec<f64>]) -> (f64, f64) {
    let all = || v.iter().flatten().copied();
    let (lo, hi) = (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max));
    match f {
        // What matters is how near to 1 it is.
        Field::Safety => (lo.min(1.0), hi.min((lo * 8.0).max(3.0))),
        Field::Life => (lo.floor(), 9.0),
        _ => (lo, hi),
    }
}

/// How far each node goes, for one unit of the scale.
fn moves(o: &Outcome, mode: usize) -> Option<&[Vec<DVec3>]> {
    match &o.found {
        Found::Static(a) | Found::Drop(a, _) => Some(&a.moves),
        Found::Modes(m) => m.get(mode).map(|m| &m.shape[..]),
        _ => None,
    }
}

/// How many times larger the bending is shown than it is.
pub fn scale(cad: &Cad, o: &Outcome) -> f64 {
    let Some(u) = moves(o, cad.sim.mode) else { return 0.0 };
    if let (Some(s), Found::Static(_)) = (cad.sim.scale, &o.found) {
        return s;
    }
    let most = u.iter().flatten().map(|u| u.length()).fold(0.0, f64::max);
    if most <= 0.0 { 0.0 } else { cad.model_extent() as f64 * 0.08 / most }
}

fn placed(cad: &Cad, o: &Outcome) -> Vec<Vec<DVec3>> {
    let by = if cad.sim.bent || matches!(o.found, Found::Modes(_)) { scale(cad, o) * cad.sim.phase } else { 0.0 };
    let u = moves(o, cad.sim.mode).filter(|_| cad.sim.field != Some(Field::Mesh));
    o.meshes.iter().enumerate().map(|(b, (_, m))| match u {
        Some(u) => m.nodes.iter().zip(&u[b]).map(|(p, u)| *p + *u * by).collect(),
        None => m.nodes.clone(),
    }).collect()
}

/// The model as the study sees it, to be drawn in its place.
pub fn model(cad: &Cad) -> Option<Mesh> {
    let (o, f) = (cad.sim.outcome.as_ref()?, cad.sim.field?);
    if let Some(d) = super::more::drawn(o, f) {
        return Some(triangles(cad, d, f));
    }
    let at = placed(cad, o);
    let v = values(o, f, cad.sim.mode);
    let (lo, hi) = v.as_ref().map_or((0.0, 1.0), |v| span(f, v));
    let (mut pos, mut nor, mut col, mut idx) = (vec![], vec![], vec![], vec![]);
    // Four pieces of each side, sixteen where colors change.
    let sides: usize = o.meshes.iter().map(|m| m.1.skin.len()).sum();
    let n = if v.is_none() || sides > 60_000 { 1usize } else if cad.sim.play || sides > 15_000 { 2 } else { 4 };
    for (b, (_, m)) in o.meshes.iter().enumerate() {
        for s in &m.skin {
            let x = s.map(|i| at[b][i as usize]);
            let w = v.as_ref().map(|v| s.map(|i| v[b][i as usize]));
            let base = pos.len() as u32;
            for i in 0..=n {
                for j in 0..=n - i {
                    let (g, up) = mendy_fea::element::side(&x, [i as f64 / n as f64, j as f64 / n as f64]);
                    let p: DVec3 = (0..6).map(|k| x[k] * g[k]).sum();
                    pos.push(p.as_vec3().to_array());
                    nor.push(up.normalize_or_zero().as_vec3().to_array());
                    let c = match &w {
                        Some(w) => {
                            let t = ((0..6).map(|k| w[k] * g[k]).sum::<f64>() - lo) / (hi - lo).max(1e-300);
                            ramp(if low(f) { 1.0 - t } else { t })
                        }
                        None => [0.72, 0.80, 0.90],
                    };
                    col.push(Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array());
                }
            }
            let id = |i: usize, j: usize| base + (i * (n + 1) - i * i.saturating_sub(1) / 2 + j) as u32;
            for i in 0..n {
                for j in 0..n - i {
                    idx.extend([id(i, j), id(i + 1, j), id(i, j + 1)]);
                    if j + 1 < n - i {
                        idx.extend([id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]);
                    }
                }
            }
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    mesh.insert_indices(Indices::U32(idx));
    Some(mesh)
}

/// A shape of its own triangles, and the air around it as thin tubes.
fn triangles(cad: &Cad, d: &super::more::Drawn, f: Field) -> Mesh {
    let (lo, hi) = super::more::range(d, f).unwrap_or((0.0, 1.0));
    let color = |x: Option<f64>| {
        let c = x.map_or([0.72, 0.80, 0.90], |x| ramp((x - lo) / (hi - lo).max(1e-300)));
        Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array()
    };
    let (mut pos, mut nor, mut col, mut idx) = (vec![], vec![], vec![], vec![]);
    for ((t, n), v) in d.triangles.iter().zip(&d.normals).zip(&d.values) {
        for k in 0..3 {
            idx.push(pos.len() as u32);
            pos.push(t[k].as_vec3().to_array());
            nor.push(n[k].as_vec3().to_array());
            col.push(color((f == Field::Press).then_some(v[k])));
        }
    }
    let thick = cad.model_extent() as f64 * if f == Field::Wind { 0.0045 } else { 0.0016 };
    for l in &d.lines {
        let first = pos.len() as u32;
        for (i, (p, v)) in l.iter().enumerate() {
            let along = (l[(i + 1).min(l.len() - 1)].0 - l[i.saturating_sub(1)].0).normalize_or(DVec3::X);
            // (A frame that turns with it as little as can be.)
            let x = along.cross(if along.y.abs() < 0.9 { DVec3::Y } else { DVec3::X }).normalize_or_zero();
            let y = along.cross(x);
            for k in 0..4 {
                let a = k as f64 * std::f64::consts::FRAC_PI_2;
                let u = x * a.cos() + y * a.sin();
                pos.push((*p + u * thick).as_vec3().to_array());
                nor.push(u.as_vec3().to_array());
                col.push(color((f == Field::Wind).then_some(*v)));
            }
        }
        for i in 0..l.len() as u32 - 1 {
            for k in 0..4 {
                let (a, b) = (first + i * 4 + k, first + i * 4 + (k + 1) % 4);
                idx.extend([a, b, b + 4, a, b + 4, a + 4]);
            }
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    mesh.insert_indices(Indices::U32(idx));
    mesh
}

/// Lines over it: the sides of the elements, or only the edges of the model.
pub fn lines(cad: &Cad) -> Option<Vec<[bevy::math::Vec3; 3]>> {
    let (o, f) = (cad.sim.outcome.as_ref()?, cad.sim.field?);
    if o.meshes.is_empty() {
        // Nothing was meshed: the model's own edges.
        return Some(cad.out.edges.iter().filter(|e| e.solid != usize::MAX && !cad.body_hidden(e.solid)).flat_map(|e| e.points.windows(2).map(|w| [w[0], (w[0] + w[1]) / 2.0, w[1]].map(|p| p.as_vec3()))).collect());
    }
    let at = placed(cad, o);
    let mut out = vec![];
    for (b, (_, m)) in o.meshes.iter().enumerate() {
        let mut beside: std::collections::HashMap<u32, (u32, u32)> = Default::default();
        for (s, face) in m.skin.iter().zip(&m.face) {
            for (k, (i, j)) in [(0, 1), (1, 2), (0, 2)].into_iter().enumerate() {
                let mid = s[3 + k];
                let e = beside.insert(mid, (*face, 0));
                if f == Field::Mesh && e.is_none() || e.is_some_and(|e| e.0 != *face && f != Field::Mesh) {
                    out.push([s[i], mid, s[j]].map(|v| at[b][v as usize].as_vec3()));
                }
            }
        }
    }
    Some(out)
}

fn arrow(p: &egui::Painter, a: Pos2, b: Pos2, c: Color32) {
    let d = b - a;
    if d.length() < 3.0 {
        p.circle_filled(b, 3.0, c);
        return;
    }
    let u = d / d.length();
    let s = vec2(-u.y, u.x);
    p.line_segment([a, b - u * 5.0], Stroke::new(1.8, c));
    p.add(egui::Shape::convex_polygon(vec![b, b - u * 8.0 + s * 3.4, b - u * 8.0 - s * 3.4], c, Stroke::NONE));
}

/// A few places spread over a face, and the way out of it there.
fn spots(cad: &Cad, face: usize) -> Vec<(DVec3, DVec3)> {
    let m = &cad.out.mesh;
    let at = |i: u32| { let p = m.positions[i as usize]; DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64) };
    let all: Vec<(DVec3, DVec3, f64)> = m.indices.chunks_exact(3).zip(&m.tri_face).filter(|t| *t.1 == face).map(|(t, _)| {
        let (a, b, c) = (at(t[0]), at(t[1]), at(t[2]));
        let n = (b - a).cross(c - a);
        ((a + b + c) / 3.0, n.normalize_or_zero(), n.length())
    }).collect();
    let Some(first) = all.iter().max_by(|a, b| a.2.total_cmp(&b.2)) else { return vec![] };
    let mut out = vec![(first.0, first.1)];
    let mut far: Vec<f64> = all.iter().map(|t| t.0.distance(first.0)).collect();
    while out.len() < 5 {
        let Some((i, d)) = far.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
        if d < cad.model_extent() as f64 * 0.03 {
            break;
        }
        out.push((all[i].0, all[i].1));
        all.iter().zip(&mut far).for_each(|(t, d)| *d = d.min(t.0.distance(all[i].0)));
    }
    out
}

/// Arrows and scale, over the model.
pub fn overlay(ctx: &egui::Context, vp: egui::Rect, cad: &mut Cad, vi: &ViewInfo) {
    let Some(s) = study(cad) else { return };
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("sim_overlay"))).with_clip_rect(vp);
    let to = |q: DVec3| { let s = vi.to_screen_d(q); pos2(s.x, s.y) };
    let long = 34.0 * vi.scale as f64;
    let editing = cad.sim.edit.as_ref();
    let items = s.items.iter().enumerate().filter(|(i, x)| !x.suppressed && editing.is_none_or(|e| e.which != Some(*i))).map(|x| x.1).chain(editing.map(|e| &e.item));
    // Which way it falls, or the air blows.
    use mendy_document::simulation::StudyKind;
    let go = match s.kind {
        StudyKind::Drop => Some((s.drop.way, Color32::from_rgb(200, 30, 30))),
        StudyKind::Airflow if cad.sim.field != Some(Field::Wind) => Some((s.air.way, Color32::from_rgb(20, 110, 200))),
        _ => None,
    };
    if let (Some((w, c)), Some((lo, hi)), false) = (go, cad.out.bbox, cad.sim.play) {
        let d = super::more::direction(w);
        let (m, h) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
        // Before it in the wind, below it when it falls.
        let from = if s.kind == StudyKind::Drop { m + d * (h.dot(d.abs()) + long * 0.3) } else { m - d * (h.dot(d.abs()) + long * 2.2) };
        let side = d.any_orthonormal_vector();
        for k in [-1.0, 0.0, 1.0] {
            let q = from + side * (k * h.dot(side.abs()) * 0.7);
            arrow(&p, to(q), to(q + d * long * 1.7), c);
        }
    }
    if cad.sim.field != Some(Field::Mesh) && !cad.sim.play {
        for i in items {
            let c = if i.what.holds() { Color32::from_rgb(0, 140, 60) } else if i.what.thermal() { Color32::from_rgb(215, 60, 20) } else { Color32::from_rgb(130, 40, 170) };
            if let What::Gravity { toward, reverse, .. } = i.what {
                let d = toward.vector().unwrap_or(DVec3::Y) * if reverse { 1.0 } else { -1.0 };
                if let Some((lo, hi)) = cad.out.bbox {
                    let m = (lo + hi) / 2.0;
                    arrow(&p, to(m), to(m + d * long * 1.8), Color32::from_rgb(200, 30, 30));
                }
                continue;
            }
            for f in super::faces_of(cad, i) {
                let axis = cad.out.faces[f].axis;
                if let (What::Bolt { .. }, Some((_, d))) = (i.what, axis) {
                    let q = cad.out.faces[f].center;
                    p.line_segment([to(q - d * long), to(q + d * long)], Stroke::new(3.0, Color32::from_rgb(70, 90, 120)));
                    p.circle_filled(to(q), 4.5, Color32::from_rgb(70, 90, 120));
                    continue;
                }
                for (q, n) in spots(cad, f) {
                    match i.what {
                        What::Fixed | What::Moved(_) => for d in [DVec3::X, DVec3::Y, DVec3::Z] {
                            let d = d * if d.dot(n) < 0.0 { -1.0 } else { 1.0 };
                            arrow(&p, to(q + d * long * 0.7), to(q), c);
                        },
                        What::Roller => arrow(&p, to(q + n * long * 0.8), to(q), c),
                        What::Hinge | What::Cylinder(_) => {
                            arrow(&p, to(q + n * long * 0.7), to(q), c);
                            if let Some((_, d)) = axis {
                                p.line_segment([to(q - d * long * 0.4), to(q + d * long * 0.4)], Stroke::new(1.8, c));
                            }
                        }
                        What::Force { toward, reverse, .. } | What::Bearing { toward, reverse, .. } => {
                            let d = toward.vector().unwrap_or(-n) * if reverse { -1.0 } else { 1.0 };
                            // (Outside the model, wherever it points.)
                            if d.dot(n) <= 0.0 { arrow(&p, to(q - d * long), to(q), c) } else { arrow(&p, to(q), to(q + d * long), c) }
                        }
                        What::Pressure { reverse, .. } => if reverse { arrow(&p, to(q), to(q + n * long * 0.8), c) } else { arrow(&p, to(q + n * long * 0.8), to(q), c) },
                        What::Torque { reverse, .. } => if let Some((o, d)) = axis {
                            let t = d.cross(q - o).normalize_or_zero() * if reverse { -1.0 } else { 1.0 };
                            arrow(&p, to(q - t * long * 0.5), to(q + t * long * 0.5), c);
                        },
                        What::Bolt { .. } | What::Kept => {}
                        What::Centrifugal { .. } => arrow(&p, to(q), to(q + n * long), c),
                        _ => arrow(&p, to(q + n * long * 0.8), to(q), c),
                    }
                }
            }
        }
    }
    // (In the colors that suit the view, whatever the panels are.)
    legend(&crate::theme::keep(&p, vp.shrink(0.5)), vp, cad, &to);
}

fn legend(p: &egui::Painter, vp: egui::Rect, cad: &Cad, to: &dyn Fn(DVec3) -> Pos2) {
    let (Some(o), Some(f)) = (&cad.sim.outcome, cad.sim.field) else { return };
    let ink = if crate::looks::dark_view(cad) { Color32::from_rgb(235, 238, 242) } else { Color32::from_rgb(25, 25, 25) };
    let left = pos2(vp.left() + 14.0, vp.top() + 48.0);
    let mut head = vec![format!("Study: {}   ({})", o.study.name, o.study.kind.name()), f.name().to_string()];
    if let (Field::Mode, Found::Modes(m)) = (f, &o.found) && let Some(x) = m.get(cad.sim.mode) {
        head[1] = if o.study.kind == mendy_document::simulation::StudyKind::Buckling { format!("Mode {}: load factor {}", cad.sim.mode + 1, num(x.value)) } else { format!("Mode {}: {} Hz", cad.sim.mode + 1, num(x.value)) };
    }
    if moves(o, cad.sim.mode).is_some() && f != Field::Mesh && matches!(o.found, Found::Static(_) | Found::Drop(..)) {
        head.push(if cad.sim.bent { format!("Deformation scale: {}", num(scale(cad, o))) } else { "Not deformed".into() });
    }
    if !super::fresh(cad) {
        head.push("The study or the part has changed: run it again.".into());
    }
    for (i, t) in head.iter().enumerate() {
        let c = if t.contains("run it again") { Color32::from_rgb(200, 60, 0) } else { ink };
        p.text(left + vec2(0.0, i as f32 * 16.0), Align2::LEFT_TOP, t, FontId::proportional(12.5), c);
    }
    let v = values(o, f, cad.sim.mode);
    let Some((lo, hi)) = v.as_ref().map(|v| span(f, v)).or_else(|| super::more::range(super::more::drawn(o, f)?, f)) else { return };
    let h = (vp.height() * 0.5).clamp(120.0, 320.0);
    let bar = egui::Rect::from_min_size(pos2(vp.right() - 118.0, vp.center().y - h / 2.0), vec2(18.0, h));
    let title = if f == Field::Mode { "Amplitude".into() } else if f.unit().is_empty() { f.name().to_string() } else { format!("{} ({})", f.name().split(' ').next().unwrap(), f.unit()) };
    p.text(bar.left_top() + vec2(0.0, -10.0), Align2::LEFT_BOTTOM, title, FontId::proportional(12.0), ink);
    for i in 0..48 {
        let t = i as f64 / 47.0;
        let c = ramp(if low(f) { t } else { 1.0 - t });
        let y = bar.top() + h * i as f32 / 48.0;
        p.rect_filled(egui::Rect::from_min_size(pos2(bar.left(), y), vec2(bar.width(), h / 48.0 + 0.7)), 0.0, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8));
    }
    for i in 0..=8 {
        let t = i as f64 / 8.0;
        let y = bar.top() + h * i as f32 / 8.0;
        p.line_segment([pos2(bar.right(), y), pos2(bar.right() + 4.0, y)], Stroke::new(1.0, ink));
        let x = hi - (hi - lo) * t;
        // (Next to nothing beside the rest is nothing.)
        let x = if x.abs() < 1e-5 * hi.abs().max(lo.abs()) { 0.0 } else { x };
        p.text(pos2(bar.right() + 7.0, y), Align2::LEFT_CENTER, words(f, x), FontId::proportional(11.5), ink);
    }
    let Some(v) = v.filter(|_| f != Field::Mode && !cad.sim.play) else { return };
    // Where the highest is (of safety, the lowest).
    let at = placed(cad, o);
    let all = v.iter().enumerate().flat_map(|(b, v)| v.iter().enumerate().map(move |(i, x)| (b, i, *x)));
    let most = if low(f) { all.min_by(|a, b| a.2.total_cmp(&b.2)) } else { all.max_by(|a, b| a.2.total_cmp(&b.2)) };
    if let Some((b, i, x)) = most {
        let q = to(at[b][i]);
        let text = format!("{}: {}", if low(f) { "Min" } else { "Max" }, words(f, x));
        let g = p.layout_no_wrap(text, FontId::proportional(12.0), Color32::from_rgb(20, 20, 20));
        let r = egui::Rect::from_min_size(q + vec2(18.0, -34.0), g.size() + vec2(10.0, 6.0));
        p.line_segment([q, r.left_bottom()], Stroke::new(1.2, ink));
        p.circle_stroke(q, 3.5, Stroke::new(1.5, ink));
        p.rect(r, 2.0, Color32::from_rgb(255, 255, 235), Stroke::new(1.0, Color32::from_rgb(120, 120, 120)), egui::StrokeKind::Inside);
        p.galley(r.min + vec2(5.0, 3.0), g, Color32::BLACK);
    }
}
