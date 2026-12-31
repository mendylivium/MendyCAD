//! Plans: components that are only a drawing, as a DXF of a building put
//! under an assembly. They have no body; their sketches are what they are.

use crate::assembly::{Assembly, Pose};
use crate::document::{Document, FeatureKind, PlaneRef};
use crate::sketch::EntityKind;
use crate::{DVec2, DVec3};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

/// A line or curve of a plan, or the outline of a letter.
#[derive(Clone, Debug)]
pub struct Line {
    pub pts: Vec<DVec3>,
    /// Construction geometry.
    pub dashed: bool,
    pub letter: bool,
    /// The middle of a circle or arc.
    pub center: Option<DVec3>,
}

/// If the part is a plan: sketches on the planes of the part and nothing
/// that makes a body.
pub fn is_plan(d: &Document) -> bool {
    let mut some = false;
    for f in d.features[..d.active_len()].iter().filter(|f| !f.suppressed) {
        match &f.kind {
            FeatureKind::Sketch { plane: PlaneRef::Std(_), sketch } => some |= sketch.live_entities().any(|(_, e)| e.reference.is_none()),
            _ => return false,
        }
    }
    some
}

/// What is drawn of it, so that it is worked out again only when it changed.
fn mark(d: &Document) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    for f in &d.features[..d.active_len()] {
        let FeatureKind::Sketch { plane, sketch } = &f.kind else { continue };
        (f.id.0, f.suppressed, d.visible(f.id), format!("{plane:?}")).hash(&mut h);
        (sketch.entities.len(), sketch.points.len()).hash(&mut h);
        for p in &sketch.points {
            (p.pos.x.to_bits(), p.pos.y.to_bits()).hash(&mut h);
        }
        for (_, e) in sketch.live_entities() {
            e.construction.hash(&mut h);
            if let EntityKind::Circle { radius, .. } = e.kind {
                radius.to_bits().hash(&mut h);
            }
        }
        for (_, t) in sketch.live_texts() {
            (&t.resolved, &t.font, t.height.to_bits(), t.angle_deg.to_bits()).hash(&mut h);
        }
    }
    h.finish()
}

/// The lines of a plan, in the space of the part.
pub fn lines(d: &Document) -> Arc<Vec<Line>> {
    static KEPT: Mutex<Option<HashMap<u64, Arc<Vec<Line>>>>> = Mutex::new(None);
    let k = mark(d);
    if let Some(l) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&k)) {
        return l.clone();
    }
    let mut out = vec![];
    for f in d.features[..d.active_len()].iter().filter(|f| !f.suppressed && d.visible(f.id)) {
        let FeatureKind::Sketch { plane: PlaneRef::Std(plane), sketch } = &f.kind else { continue };
        let frame = plane.frame();
        let to = |v: Vec<DVec2>| v.into_iter().map(|p| frame.to_world(p)).collect::<Vec<_>>();
        for (i, e) in sketch.live_entities() {
            if e.reference.is_some() || matches!(e.kind, EntityKind::Point { .. }) {
                continue;
            }
            let center = match e.kind {
                EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } => Some(frame.to_world(sketch.p(center))),
                _ => None,
            };
            out.push(Line { pts: to(crate::sketch_ops::entity_samples(sketch, i)), dashed: e.construction, letter: false, center });
        }
        for (_, t) in sketch.live_texts() {
            for mut l in sketch.text_outlines(t) {
                l.extend(l.first().copied());
                out.push(Line { pts: to(l), dashed: false, letter: true, center: None });
            }
        }
    }
    out.retain(|l| l.pts.len() > 1);
    let out = Arc::new(out);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_default();
    if kept.len() > 40 {
        kept.clear();
    }
    kept.insert(k, out.clone());
    out
}

/// The plans of an assembly that are shown: the component they are in (that
/// of the subassembly, for one inside of it), where, and their lines.
pub fn of(a: &Assembly) -> Vec<(u32, Pose, Arc<Vec<Line>>)> {
    let mut out = vec![];
    for c in a.comps.iter().filter(|c| !c.hidden && !c.suppressed) {
        let Some(s) = a.slot(c.part) else { continue };
        match &s.sub {
            Some(sub) => out.extend(of(sub).into_iter().map(|(_, p, l)| (c.id, c.pose.then(&p), l))),
            None if is_plan(&s.doc) => out.push((c.id, c.pose, lines(&s.doc))),
            None => {}
        }
    }
    out
}

/// The box around the plans that are shown.
pub fn bounds(a: &Assembly) -> Option<(DVec3, DVec3)> {
    let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    for (_, pose, lines) in of(a) {
        for p in lines.iter().flat_map(|l| &l.pts) {
            let p = pose.point(*p);
            (lo, hi) = (lo.min(p), hi.max(p));
        }
    }
    lo.is_finite().then_some((lo, hi))
}

/// A part of a DXF that lies on the floor (the Top Plane), as it is put
/// under an assembly.
pub fn part(name: &str, r: crate::import::dxf::Read) -> Document {
    let mut d = Document::new(name);
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(crate::document::StdPlane::Top), sketch: r.sketch });
    d.rename_feature(id, name);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_lies_on_the_floor() {
        let f = "0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n20\n0\n11\n4000\n21\n3000\n0\nTEXT\n1\nHall\n10\n100\n20\n200\n40\n250\n0\nENDSEC\n0\nEOF\n";
        let r = crate::import::dxf::read(f.as_bytes()).unwrap();
        assert_eq!((r.count, r.texts, r.skipped.len()), (1, 1, 0));
        let d = part("Plan", r);
        assert!(is_plan(&d) && !is_plan(&Document::new("Empty")));
        let l = lines(&d);
        assert!(l.len() > 4, "the letters too");
        assert!(l.iter().flat_map(|l| &l.pts).all(|p| p.y.abs() < 1e-9));
        assert!(l[0].pts[1].distance(DVec3::new(4000.0, 0.0, -3000.0)) < 1e-6);
        // Words are to be read, not to be cut out.
        let FeatureKind::Sketch { sketch, .. } = &d.features[0].kind else { panic!() };
        assert!(sketch.text_loops().is_empty());
        let mut a = Assembly::new("A");
        let part = a.add_part(d, None);
        let c = a.add_comp(part, Pose { t: DVec3::new(0.0, 10.0, 0.0), q: crate::DQuat::IDENTITY });
        assert_eq!(of(&a).len(), 1);
        assert!((bounds(&a).unwrap().0.y - 10.0).abs() < 1e-9);
        a.comp_mut(c).unwrap().hidden = true;
        assert!(of(&a).is_empty() && bounds(&a).is_none());
    }
}
