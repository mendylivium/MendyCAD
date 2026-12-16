//! Selected Contours of Extrude and Revolve: areas of the sketch picked in
//! the graphics area, where the curves of the sketch cross.

use bevy::math::{DVec2, Vec2};
use mendy_document::profile::Areas;
use mendy_document::sketch::Sketch;
use mendy_document::{FeatureId, FeatureKind};
use std::sync::Arc;

use crate::state::{Cad, PmFocus};
use crate::view::ViewInfo;

/// What the sketch looks like, to tell when its areas must be found again.
pub fn sketch_key(sk: &Sketch) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in &sk.points {
        (p.pos.x.to_bits(), p.pos.y.to_bits(), p.deleted).hash(&mut h);
    }
    for e in &sk.entities {
        (e.deleted, e.construction, format!("{:?}", e.kind)).hash(&mut h);
    }
    sk.texts.len().hash(&mut h);
    h.finish()
}

/// The picks of the feature being made or edited, and its sketch.
pub fn picks(cad: &Cad) -> Option<(FeatureId, &[[f64; 2]])> {
    match &cad.pm.as_ref()?.draft {
        FeatureKind::Extrude { sketch, params, .. } => Some((*sketch, &params.contours)),
        FeatureKind::Revolve { sketch, more, .. } => Some((*sketch, &more.contours)),
        _ => None,
    }
}

fn picks_mut(cad: &mut Cad) -> Option<&mut Vec<[f64; 2]>> {
    match &mut cad.pm.as_mut()?.draft {
        FeatureKind::Extrude { params, .. } => Some(&mut params.contours),
        FeatureKind::Revolve { more, .. } => Some(&mut more.contours),
        _ => None,
    }
}

/// Are areas being picked: the Selected Contours box has the focus.
pub fn picking(cad: &Cad) -> bool {
    cad.pm.as_ref().is_some_and(|p| p.focus == PmFocus::Contours) && picks(cad).is_some_and(|(s, _)| cad.doc.sketch(s).is_some())
}

/// The areas of a sketch, found once while it stays the same.
pub fn areas(cad: &mut Cad, sketch: FeatureId) -> Option<Arc<Areas>> {
    let sk = cad.doc.sketch(sketch)?;
    let key = sketch_key(sk);
    if let Some((id, k, a)) = &cad.contour_areas {
        if *id == sketch && *k == key {
            return Some(a.clone());
        }
    }
    let a = Arc::new(Areas::of(sk));
    cad.contour_areas = Some((sketch, key, a.clone()));
    Some(a)
}

/// The areas picked, by number.
pub fn picked(a: &Areas, picks: &[[f64; 2]]) -> Vec<usize> {
    let mut out = vec![];
    for p in picks {
        if let Some(k) = a.at(DVec2::new(p[0], p[1])) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

/// The area under the pointer and where on the sketch it is.
fn under(cad: &mut Cad, vi: &ViewInfo, cur: Vec2) -> Option<(usize, DVec2)> {
    let (sketch, _) = picks(cad)?;
    let frame = cad.out.frames.get(&sketch).copied()?;
    let p = vi.on_frame(cur, &frame)?;
    let a = areas(cad, sketch)?;
    a.at(p).map(|k| (k, p))
}

/// Light the area under the pointer; a click picks it or lets it go.
/// Returns true when the click was taken.
pub fn input(cad: &mut Cad, vi: &ViewInfo, cur: Vec2, clicked: bool) -> bool {
    if !picking(cad) {
        cad.contour_hot = None;
        return false;
    }
    let hit = under(cad, vi, cur);
    cad.contour_hot = hit.map(|h| h.0);
    let (true, Some((k, p))) = (clicked, hit) else { return false };
    let Some((sketch, _)) = picks(cad) else { return false };
    let Some(a) = areas(cad, sketch) else { return false };
    let Some(list) = picks_mut(cad) else { return false };
    let before = list.len();
    list.retain(|q| a.at(DVec2::new(q[0], q[1])) != Some(k));
    if list.len() == before {
        list.push([p.x, p.y]);
    }
    if let Some(pm) = &mut cad.pm {
        pm.preview_dirty = true;
        pm.error = None;
    }
    true
}

/// When a sketch whose contours cross is chosen with none picked, the
/// Selected Contours box takes the focus, as nothing can be made before.
pub fn ask_if_crossing(cad: &mut Cad) {
    let Some((sketch, list)) = picks(cad) else { return };
    if !list.is_empty() || cad.pm.as_ref().is_some_and(|p| p.focus == PmFocus::Contours) {
        return;
    }
    let crossing = cad.doc.sketch(sketch).and_then(mendy_document::profile::contours_cross_holes);
    if crossing.is_some() {
        if let Some(pm) = &mut cad.pm {
            pm.focus = PmFocus::Contours;
        }
    }
}
