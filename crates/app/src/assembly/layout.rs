//! Sketches of the assembly itself: they lay out where components go, which
//! are then mated to their lines, circles and points.
//!
//! They are kept as a document of sketches and the planes these lie on
//! (`Assembly::sketches`). While one is drawn that document is in front, as
//! a part edited in its place would be, so that all of the Sketch tab works
//! on it; the components stay in sight around it (`Cad::ghost`).

use std::sync::Arc;

use mendy_document::sketch::EntityKind;
use mendy_kernel::EdgeInfo;

use super::*;
use crate::state::AfterSketch;

/// `Asm::editing` while a sketch of the assembly is drawn.
pub const LAYOUT: u32 = u32::MAX;

/// Is a sketch of the assembly being drawn, or its plane chosen?
pub fn active(cad: &Cad) -> bool {
    cad.asm.as_ref().is_some_and(|a| a.editing == Some(LAYOUT))
}

/// The document that is in front for them: the one kept, or a new one.
fn document(asm: &Asm) -> Document {
    let mut doc = asm.a.sketches.as_deref().cloned().unwrap_or_else(|| Document::new(&asm.a.name));
    doc.name.clone_from(&asm.a.name);
    doc.units = asm.a.units;
    doc
}

/// The assembly shows its sketches: what `cad.doc` is while it is in front.
pub(super) fn bring(asm: &Asm, cad: &mut Cad) {
    cad.doc = document(asm);
}

/// Where the sketches lie, beside the components in the picture.
pub(super) fn add_frames(asm: &Asm, cad: &mut Cad) {
    if let Some((_, out)) = &asm.layout {
        cad.out.frames.extend(out.frames.iter().map(|(k, v)| (*k, *v)));
    }
}

/// The components as they are now, for around the sketch, and the color of
/// each triangle.
fn around(asm: &Asm) -> (BuildOutput, Vec<[f32; 4]>) {
    let (mut items, mut tint) = (vec![], vec![]);
    for c in asm.a.comps.iter().filter(|c| !c.hidden && !c.suppressed) {
        let Some(shape) = asm.shapes.get(&c.part) else { continue };
        let label = Label { part: c.part, comp: c.id, name: String::new(), material: None };
        tint.extend(shape.tints(None));
        match asm.flexed(c.id) {
            Some((_, shape, inner)) => items.extend(shape.kids.iter().map(|k| (&*k.out, c.pose.then(&asm.kid_pose(c, inner, k.id)), label.clone()))),
            None => items.push((&*shape.out, c.pose, label)),
        }
    }
    (compose(items), tint)
}

/// Brings the sketches of the assembly to the front.
pub fn open(cad: &mut Cad) -> bool {
    if !cad.in_assembly() {
        return false;
    }
    cancel(cad);
    motion::leave(cad);
    let Some(mut asm) = cad.asm.take() else { return false };
    let doc = document(&asm);
    asm.editing = Some(LAYOUT);
    asm.path = cad.path.take();
    asm.dirty = cad.dirty_file;
    asm.aside = cad.drawing.take();
    let (ghost, tint) = around(&asm);
    reset_view(cad);
    cad.dirty_file = asm.dirty;
    cad.doc = doc;
    // Now, not with the next rebuild: the components are around it, no
    // longer in it.
    cad.out = BuildOutput::default();
    add_frames(&asm, cad);
    cad.out_changed();
    (cad.springs, cad.spring_colors) = (None, vec![]);
    cad.springs_version += 1;
    cad.ghost = Some(Arc::new(ghost));
    cad.ghost_tint = Arc::new(tint);
    cad.asm = Some(asm);
    true
}

/// Hands the sketches that are in front to the assembly, as one step to undo.
pub(super) fn keep(asm: &mut Asm, doc: &Document) {
    let before = asm.a.clone();
    if *doc == document(asm) {
        return;
    }
    asm.a.set_sketches(doc.clone());
    if asm.a != before {
        asm.remember(before);
        asm.dirty = true;
    }
}

/// The assembly comes back to the front.
pub fn close(cad: &mut Cad) {
    if !active(cad) {
        return;
    }
    cad.awaiting_sketch_plane = false;
    cad.replane = None;
    finish(cad);
    let picked: Vec<Sel> = cad.selection.iter().copied().filter(|s| matches!(s, Sel::Feature(_))).collect();
    back(cad);
    let there = |s: &Sel| matches!(s, Sel::Feature(f) if cad.asm.as_ref().and_then(|a| a.a.sketches.as_ref()).is_some_and(|d| d.get(*f).is_some()));
    cad.selection = picked.into_iter().filter(there).collect();
}

/// Once the sketch is done, or none was begun: back to the assembly.
pub fn settle(cad: &mut Cad) {
    let open = cad.sketch.is_some() || cad.awaiting_sketch_plane || cad.ai.sketch.is_some() || cad.lent;
    if active(cad) && !open {
        close(cad);
    }
}

/// What a sketch is to lie on, out of what is selected.
enum On {
    Plane(PlaneRef),
    /// A flat face or a plane of a component: where it is now.
    Place(DVec3, DVec3),
}

fn place(cad: &Cad, s: &Sel) -> Option<On> {
    let asm = cad.asm.as_ref()?;
    match *s {
        Sel::Plane(p) => Some(On::Plane(PlaneRef::Std(p))),
        Sel::Feature(f) if cad.doc.get(f)?.kind.is_plane() => Some(On::Plane(PlaneRef::Feature(f))),
        Sel::CompPlane(c, p) => asm.plane_frame(c, p).map(|f| On::Place(f.origin, f.normal())),
        Sel::Face(i) => {
            let f = cad.out.faces.get(i).filter(|f| f.planar)?;
            // (Not where the exploded view has it.)
            let apart = asm.span_of(s).and_then(|x| Some(x.pose.t - asm.a.comp(x.comp)?.pose.t)).unwrap_or_default();
            Some(On::Place(f.center - apart, f.normal))
        }
        _ => None,
    }
}

/// The Sketch button of an assembly: edits the sketch selected, begins one on
/// the plane or flat face selected, or asks for one.
pub fn sketch(cad: &mut Cad) {
    if !cad.in_assembly() || cad.asm.as_ref().is_some_and(|a| a.dragging() || a.locked()) {
        return;
    }
    let edit = cad.selection.iter().find_map(|s| if let Sel::Feature(f) = s { cad.doc.sketch(*f).map(|_| *f) } else { None });
    if let Some(f) = edit {
        return self::edit(cad, f);
    }
    let on = cad.selection.iter().find_map(|s| place(cad, s));
    if !open(cad) {
        return;
    }
    match on {
        Some(On::Plane(p)) => commands::start_sketch(cad, p, AfterSketch::None),
        Some(On::Place(c, n)) => commands::sketch_on_other(cad, c, n, AfterSketch::None),
        None => {
            cad.awaiting_sketch_plane = true;
            cad.set_status("Select a plane, or a flat face of a component, to sketch on.");
        }
    }
}

pub fn edit(cad: &mut Cad, f: FeatureId) {
    if cad.doc.sketch(f).is_some() && open(cad) {
        commands::edit_sketch(cad, f);
    }
}

/// Changes the sketches from outside, as one step to undo: their names, and
/// which are shown.
pub fn change_doc(cad: &mut Cad, f: impl FnOnce(&mut Document)) {
    change(cad, |asm| {
        let mut doc = document(asm);
        f(&mut doc);
        asm.a.set_sketches(doc);
    });
    // (The tree shows it in this very frame.)
    with(cad, |asm, cad| bring(asm, cad));
}

/// For the file, while one is drawn: the assembly with it as it is so far.
pub fn so_far(cad: &Cad) -> Option<Assembly> {
    let asm = cad.asm.as_ref().filter(|a| a.editing == Some(LAYOUT))?;
    let mut a = asm.a.clone();
    a.sketches = (!cad.doc.features.is_empty()).then(|| Arc::new(cad.doc.clone()));
    Some(a)
}

/// Its name as a mate or the tree tells it: Line2@Sketch1.
fn name(doc: &Document, geo: &Geo) -> Option<String> {
    let what = match *geo {
        Geo::SketchLine(f, e) => {
            let kind = match doc.sketch(f).and_then(|s| s.entities.get(e)).map(|e| &e.kind) {
                Some(EntityKind::Circle { .. }) => "Circle",
                Some(EntityKind::Arc { .. }) => "Arc",
                _ => "Line",
            };
            format!("{kind}{}", e + 1)
        }
        Geo::SketchPoint(_, p) => format!("Point{}", p + 1),
        _ => return None,
    };
    Some(format!("{what}@{}", geo.sketch().and_then(|f| doc.get(f)).map_or("Sketch", |f| f.name.as_str())))
}

/// Lines of a sketch as edges, for what picks edges. Of no body.
fn as_edge(points: Vec<DVec3>) -> EdgeInfo {
    EdgeInfo { points: points.clone(), fine: points, long: 0.0, solid: usize::MAX, index: usize::MAX }
}

impl Asm {
    /// Where the sketches lie, worked out again if they changed.
    pub(super) fn build_layout(&mut self, kernel: &mut Kernel) {
        let Some(doc) = &self.a.sketches else {
            self.layout = None;
            return;
        };
        if self.layout.as_ref().is_some_and(|(d, _)| Arc::ptr_eq(d, doc)) {
            return;
        }
        let out = kernel.assembly_shape(doc, false);
        self.layout = Some((doc.clone(), Arc::new(out)));
    }

    /// A sketch of the assembly that is shown or referred to, and its plane.
    fn layout_sketch(&self, f: FeatureId) -> Option<(&mendy_document::sketch::Sketch, Frame)> {
        let (doc, out) = self.layout.as_ref()?;
        Some((doc.sketch(f)?, *out.frames.get(&f)?))
    }

    /// What a mate to a line or a point of a sketch holds on to.
    pub(super) fn layout_geom(&self, geo: &Geo) -> Option<Geom> {
        let (s, f) = self.layout_sketch(geo.sketch()?)?;
        match *geo {
            Geo::SketchLine(_, e) => {
                let x = s.entities.get(e).filter(|x| !x.deleted)?;
                match x.kind {
                    EntityKind::Line { a, b } => {
                        let (a, b) = (f.to_world(s.p(a)), f.to_world(s.p(b)));
                        Some(Geom::Line(a, (b - a).try_normalize()?))
                    }
                    EntityKind::Circle { center, .. } | EntityKind::Arc { center, .. } => Some(Geom::Circle(f.to_world(s.p(center)), f.normal(), s.radius(e)?)),
                    _ => None,
                }
            }
            Geo::SketchPoint(_, p) => s.live_entities().any(|(e, _)| s.entity_points(e).contains(&p)).then(|| Geom::Point(f.to_world(s.p(p)))),
            _ => None,
        }
    }

    pub(super) fn layout_name(&self, geo: &Geo) -> String {
        self.a.sketches.as_deref().and_then(|d| name(d, geo)).unwrap_or_else(|| "Sketch".into())
    }

    /// The line, circle, arc or point of a sketch of the assembly under the
    /// cursor, while a mate asks for one. They are drawn over the components
    /// and picked first.
    pub(super) fn layout_at(&self, cad: &Cad, vi: &crate::view::ViewInfo, at: Vec2) -> Option<Sel> {
        if !matches!(&self.pm, Some(Pm { draft: Draft::Mate(_), .. })) || !cad.filter.takes_other() {
            return None;
        }
        let doc = self.a.sketches.as_ref()?;
        let mut best: Option<(f64, Sel)> = None;
        let mut take = |d: f64, s: Sel| {
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, s));
            }
        };
        for f in doc.features.iter().filter(|f| doc.visible(f.id)) {
            let Some((s, frame)) = self.layout_sketch(f.id) else { continue };
            let Some(q) = vi.on_frame(at, &frame) else { continue };
            for (e, x) in s.live_entities().filter(|(_, x)| x.reference.is_none()) {
                for p in s.entity_points(e) {
                    let d = s.p(p).distance(q);
                    // A point before the line it ends.
                    if d < vi.tol() * 7.0 {
                        take(d - vi.tol() * 7.0, Sel::SketchPoint(f.id, p));
                    }
                }
                if matches!(x.kind, EntityKind::Line { .. } | EntityKind::Circle { .. } | EntityKind::Arc { .. }) {
                    let d = s.distance_to_entity(e, q);
                    if d < vi.tol() * 6.0 {
                        take(d, Sel::SketchLine(f.id, e));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The lines of the sketches that are shown, in the space of `pose`: what
    /// a part edited in its place can convert and snap to.
    pub(super) fn layout_edges(&self, pose: &Pose) -> Vec<EdgeInfo> {
        let Some((doc, out)) = &self.layout else { return vec![] };
        let lines = mendy_document::sketch_ops::sketch_edges(doc, &out.frames, doc.features.len(), FeatureId(u32::MAX), false);
        lines.into_iter().map(|l| as_edge(l.into_iter().map(|p| pose.back(p)).collect())).collect()
    }
}
