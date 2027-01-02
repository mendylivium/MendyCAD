//! Connection Point: its PropertyManager, the sizes it proposes, and how it
//! is shown in the model.

use bevy::prelude::*;
use bevy_egui::egui;
use mendy_document::connect::{Connect, ConnectAt, ConnectKind, Pick, Place, Ring, bolt_circle, place, propose, ring, sizes};
use mendy_document::extra::Extra;
use mendy_document::{DVec3, FeatureId, FeatureKind};

use crate::state::{Cad, Sel};
use crate::ui::{group_opt, mm_field};
use crate::view::ViewInfo;

const GREEN: Color = Color::srgb(0.0, 0.62, 0.35);

/// The round edges of the model as it is shown, and a box round it.
fn rings(cad: &Cad) -> (Vec<Ring>, (DVec3, DVec3)) {
    let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    let mut all = vec![];
    // (Lines of sketches that can be picked are no edges.)
    for e in cad.out.edges.iter().filter(|e| e.solid < cad.out.bodies.len()) {
        e.fine.iter().for_each(|p| (lo, hi) = (lo.min(*p), hi.max(*p)));
        all.extend(ring(&e.fine));
    }
    (all, (lo, hi))
}

fn picked(cad: &Cad, at: &ConnectAt) -> Option<Pick> {
    match at {
        ConnectAt::Edge(r) => Some(Pick::Ring(ring(&cad.out.edges.get(crate::scene::find_edge(cad, r)?)?.fine)?)),
        ConnectAt::Face(r) => {
            let f = cad.out.faces.get(crate::scene::find_face(cad, r)?)?;
            match f.axis {
                _ if f.planar => Some(Pick::Flat(f.ring.map_or(f.center, |r| r.0), f.normal)),
                Some((o, axis)) if !f.cone => {
                    let axis = axis.try_normalize()?;
                    Some(Pick::Round { middle: o + axis * (f.center - o).dot(axis), axis, radius: f.radius? })
                }
                _ => None,
            }
        }
    }
}

/// What the click can be used for: a round edge, a cylinder or a flat face.
pub fn at(cad: &Cad, s: &Sel) -> Option<ConnectAt> {
    let at = match s {
        Sel::Edge(i) => ConnectAt::Edge(cad.out.edges.get(*i)?.edge_ref()),
        Sel::Face(i) => ConnectAt::Face(cad.out.faces.get(*i)?.face_ref()),
        _ => return None,
    };
    picked(cad, &at).map(|_| at)
}

/// Is this round edge where a pipe goes in? It is the mouth of a hole that
/// has a step or a bottom further in, which the pipe comes against. The bore
/// of a pipe goes right through, or on into a bend.
fn mouth(cad: &Cad, p: &Place) -> bool {
    let Some(long) = p.length else { return false };
    let inner = p.at - p.out * long;
    let edges = |f: &mendy_kernel::FaceInfo| f.edges.iter().filter_map(|e| cad.out.edges.get(*e)).collect::<Vec<_>>();
    // How far a point is from the axis, and how deep behind that end.
    let off = |q: DVec3| (q - inner).cross(p.out).length();
    let deep = |q: DVec3| (inner - q).dot(p.out);
    let near = 2e-3 * p.radius.max(1.0);
    cad.out.faces.iter().any(|f| {
        // What it comes against looks to the mouth. (The far end of a solid
        // rod looks away, and a shoulder round one is wider than it.)
        if !(f.planar && f.normal.dot(p.out) > 0.999 || f.cone) {
            return false;
        }
        let all = edges(f);
        let rim = all.iter().any(|e| e.fine.iter().all(|q| (off(*q) - p.radius).abs() < near && deep(*q).abs() < near));
        if !rim || all.iter().flat_map(|e| &e.fine).any(|q| off(*q) > p.radius + near) {
            return false;
        }
        if f.planar {
            return true;
        }
        // Beveled, as a drill leaves it: as steep as that at least (reducers
        // that are welded on are not), and in a face that is open there.
        let (r, d) = all.iter().flat_map(|e| &e.fine).map(|q| (off(*q), deep(*q))).fold((p.radius, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        let steep = if d > near { p.radius - r >= 0.9 * d } else { false };
        steep && cad.out.faces.iter().any(|m| m.planar && m.normal.dot(p.out) > 0.999 && (m.center - p.at).dot(p.out).abs() < near && {
            let all = edges(m);
            all.iter().any(|e| e.fine.iter().all(|q| (off(*q) - p.radius).abs() < near)) && all.iter().flat_map(|e| &e.fine).any(|q| off(*q) > p.radius + near)
        })
    })
}

/// Propose what it is, its size and its depth, from the model round it.
pub fn suggest(cad: &Cad, c: &mut Connect, kind: bool, size: bool, depth: bool) {
    let Some(pick) = c.at.as_ref().and_then(|a| picked(cad, a)) else { return };
    let (rings, corners) = rings(cad);
    let Some(p) = place(pick, &rings, corners, c.flip, false).ok().and_then(|l| l.into_iter().next()) else { return };
    let bolts = bolt_circle(&p, &rings);
    if kind {
        c.kind = match pick {
            _ if bolts.is_some() => ConnectKind::Flange,
            Pick::Round { .. } => ConnectKind::Socket,
            Pick::Ring(_) if mouth(cad, &p) => ConnectKind::Socket,
            _ => ConnectKind::Pipe,
        };
    }
    if size {
        c.size = propose(c.kind, 2.0 * p.radius, bolts).unwrap_or_default();
    }
    if depth {
        c.depth = if c.kind.deep() { p.length.map_or(0.0, |l| (l * 1e3).round() / 1e3) } else { 0.0 };
    }
}

/// Picked in the model. True if it is of use.
pub fn pick(cad: &Cad, c: &mut Connect, at: Option<ConnectAt>) -> bool {
    let Some(at) = at else { return false };
    // What it is follows the picks until the user says otherwise.
    let mut was = c.clone();
    suggest(cad, &mut was, true, false, false);
    let own = c.at.is_none() || was.kind == c.kind;
    c.at = Some(at);
    suggest(cad, c, own, true, true);
    true
}

pub fn panel(ui: &mut egui::Ui, cad: &Cad, c: &mut Connect, boxed: &mut dyn FnMut(&mut egui::Ui, u8, &[String], &str)) {
    group_opt(ui, "Selections", |ui| {
        let name = c.at.iter().map(|a| if matches!(a, ConnectAt::Edge(_)) { "Edge<1>" } else { "Face<1>" }.to_string()).collect::<Vec<_>>();
        boxed(ui, 0, &name, "A round edge, a cylinder or a flat face");
        crate::choice::reverse(ui, &mut c.flip, "Reverse Direction");
        ui.checkbox(&mut c.both, "Same on the other side").on_hover_text("A second one where the part ends the same way, as a valve or a filter does");
    });
    group_opt(ui, "Type", |ui| {
        let was = c.kind;
        crate::ui::combo(ui, "connect_kind", c.kind.label(), |ui| {
            for k in ConnectKind::ALL {
                ui.selectable_value(&mut c.kind, k, k.label());
            }
        });
        if c.kind != was {
            suggest(cad, c, false, true, true);
        }
    });
    group_opt(ui, "Size", |ui| {
        let told = if c.size.trim().is_empty() { "Not given" } else { c.size.as_str() }.to_string();
        crate::ui::combo(ui, "connect_size", &told, |ui| {
            ui.selectable_value(&mut c.size, String::new(), "Not given");
            for s in sizes(c.kind) {
                let name = s.clone();
                ui.selectable_value(&mut c.size, s, name);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Other");
            ui.add(egui::TextEdit::singleline(&mut c.size).desired_width(f32::INFINITY)).on_hover_text("Any size, as the part it goes to calls it");
        });
        match c.kind {
            k if k.deep() => {
                mm_field(ui, "Depth", &mut c.depth, 0.0);
            }
            ConnectKind::Flange => {
                mm_field(ui, "Thickness", &mut c.depth, 0.0);
                ui.label(egui::RichText::new("For the length of its bolts. 0: as thick as flanges of this size are.").size(11.5).weak());
            }
            _ => {}
        }
    });
}

/// Those that are shown, and the feature each is of.
fn shown(cad: &Cad) -> Vec<(Option<FeatureId>, Place)> {
    let open = cad.pm.as_ref().filter(|p| matches!(p.draft, FeatureKind::Extra(Extra::ConnectPoint(_))));
    let built = cad.out.connects.iter().filter(|(id, _)| cad.doc.visible(**id) || cad.is_selected(Sel::Feature(**id)) || cad.hover == Some(Sel::Feature(**id)));
    let built = built.filter(|(id, _)| open.is_none_or(|p| p.editing != Some(**id)));
    built.flat_map(|(id, l)| l.iter().map(|p| (Some(*id), *p))).chain(open.iter().flat_map(|_| cad.preview_connect.iter().map(|p| (None, *p)))).collect()
}

/// A ring as large as what connects there, and an arrow out of it: where it
/// is, how wide the ring is, and where the arrow ends.
fn mark(vi: &ViewInfo, p: &Place) -> (Vec3, f32, Vec3) {
    let at = p.at.as_vec3();
    let px = vi.scale * vi.magnify(vi.depth(at));
    let r = (p.radius as f32).max(px * 7.0);
    (at, r, at + p.out.as_vec3() * (px * 26.0).max(r * 0.9))
}

/// The connection point under the pointer.
pub fn hit(cad: &Cad, vi: &ViewInfo, s: Vec2) -> Option<FeatureId> {
    shown(cad).iter().find_map(|(id, p)| {
        let (at, _, tip) = mark(vi, p);
        let d = crate::view::seg_dist(s, vi.to_screen(at), vi.to_screen(tip)).0;
        id.filter(|_| d < 6.0)
    })
}

pub fn draw(cad: &Cad, vi: &ViewInfo, ov: &mut Gizmos<crate::scene::Overlay>) {
    for (id, p) in shown(cad) {
        let s = id.map(Sel::Feature);
        let c = match s {
            Some(s) if cad.is_selected(s) => crate::prefs::select(),
            Some(_) if cad.hover == s => crate::prefs::hover(),
            _ => GREEN,
        };
        let (at, r, tip) = mark(vi, &p);
        let turn = Quat::from_rotation_arc(Vec3::Z, p.out.as_vec3().normalize_or(Vec3::Z));
        // (Two, so that it is seen on an edge of the part, which it lies on.)
        for k in [1.0, 0.94] {
            ov.circle(Isometry3d::new(at, turn), r * k, c).resolution(48);
        }
        crate::scene::solid_arrow(ov, at, tip, at.distance(tip) * 0.3, c, vi);
    }
}
