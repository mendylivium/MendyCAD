//! Selection helpers as SolidWorks has them: Select Loop, Select Tangency,
//! and the Selection Filter (F5) that limits what clicks pick.

use bevy_egui::egui;
use mendy_document::{DVec3, EdgeRef, FeatureId, FeatureKind};
use mendy_kernel::BuildOutput;

use crate::icons::{Icon, icon_button};
use crate::state::{Cad, Sel};

/// What the Selection Filter lets through. All off: anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub faces: bool,
    pub edges: bool,
    pub vertices: bool,
    /// The toolbar is shown.
    pub shown: bool,
}

impl Filter {
    pub fn active(&self) -> bool {
        self.faces || self.edges || self.vertices
    }

    /// The toolbar stays while a filter is on, so that it is seen why
    /// something cannot be selected.
    pub fn visible(&self) -> bool {
        self.shown || self.active()
    }

    /// F5: shows the toolbar, or closes it, and its filters go off with it.
    pub fn toggle(&mut self) {
        *self = Filter { shown: !self.visible(), ..Default::default() };
    }

    pub fn takes_face(&self) -> bool {
        !self.active() || self.faces
    }

    pub fn takes_edge(&self) -> bool {
        !self.active() || self.edges
    }

    /// Only vertices: an edge is picked only near its ends.
    pub fn only_vertices(&self) -> bool {
        self.vertices && !self.edges
    }

    /// Anything else (planes, sketches, axes, the origin).
    pub fn takes_other(&self) -> bool {
        !self.active()
    }
}

const NEAR: f64 = 1e-4;

fn ends(out: &BuildOutput, e: usize) -> Option<(DVec3, DVec3)> {
    let p = &out.edges.get(e)?.points;
    Some((*p.first()?, *p.last()?))
}

/// The edges of the loop of `face` that `edge` belongs to.
pub fn face_loop(out: &BuildOutput, face: usize, edge: usize) -> Vec<usize> {
    let Some(f) = out.faces.get(face) else { return vec![] };
    let mut found = vec![edge];
    let mut todo = vec![edge];
    while let Some(e) = todo.pop() {
        let Some((a, b)) = ends(out, e) else { continue };
        for &o in &f.edges {
            if found.contains(&o) {
                continue;
            }
            let Some((c, d)) = ends(out, o) else { continue };
            if [a, b].iter().any(|p| p.distance(c) < NEAR || p.distance(d) < NEAR) {
                found.push(o);
                todo.push(o);
            }
        }
    }
    found.sort_unstable();
    found
}

/// The feature that made the face or edge right-clicked, or else the last one
/// selected: kept in `cad.traced`, so the tree lights it (SolidWorks finds the
/// feature of what is picked) and the menu can edit it.
pub fn trace(cad: &mut Cad, kernel: &mendy_kernel::Kernel) {
    let menu = cad.context_menu.and_then(|m| m.1);
    let pick = menu.or_else(|| cad.selection.last().copied()).filter(|s| matches!(s, Sel::Face(_) | Sel::Edge(_)));
    let key = pick.map(|s| (s, cad.out_version));
    if key == cad.traced_for {
        return;
    }
    cad.traced_for = key;
    let face = match pick {
        Some(Sel::Face(f)) => Some(f),
        Some(Sel::Edge(e)) => faces_of_edge(&cad.out, e).into_iter().next(),
        _ => None,
    };
    cad.traced = face.and_then(|f| cad.out.faces.get(f)).and_then(|f| kernel.feature_of_face(&cad.doc, f));
}

/// The faces of the features selected, or pointed at, in the tree: lit in the
/// view, so that a feature is found in the model by its row.
pub fn light_features(cad: &mut Cad, kernel: &mendy_kernel::Kernel) {
    let mut want: Vec<(FeatureId, bool)> = vec![];
    if cad.pm.is_none() && cad.sketch.is_none() {
        want.extend(cad.selection.iter().filter_map(|s| if let Sel::Feature(f) = s { Some((*f, false)) } else { None }));
        if let Some(Sel::Feature(f)) = cad.hover {
            if !want.contains(&(f, false)) {
                want.push((f, true));
            }
        }
    }
    let key = (want, cad.out_version);
    if key == cad.feature_faces_for {
        return;
    }
    let mut lit = vec![];
    for (id, hot) in &key.0 {
        lit.extend(kernel.faces_of_feature(&cad.doc, &cad.out, *id).into_iter().map(|f| (f, *hot)));
    }
    cad.feature_faces = lit;
    cad.feature_faces_for = key;
}

/// The faces an edge bounds.
pub fn faces_of_edge(out: &BuildOutput, edge: usize) -> Vec<usize> {
    out.faces.iter().enumerate().filter(|(_, f)| f.edges.contains(&edge)).map(|(i, _)| i).collect()
}

/// Select Loop: the loop the edge belongs to, on the face under the cursor
/// if it bounds it; on the other face when that loop is chosen already.
pub fn select_loop(out: &BuildOutput, edge: usize, under: Option<usize>, chosen: &[usize]) -> Vec<usize> {
    let mut faces = faces_of_edge(out, edge);
    if let Some(i) = under.and_then(|u| faces.iter().position(|f| *f == u)) {
        faces.swap(0, i);
    }
    let loops: Vec<Vec<usize>> = faces.iter().map(|f| face_loop(out, *f, edge)).collect();
    match loops.iter().position(|l| !l.iter().all(|e| chosen.contains(e))) {
        Some(i) => loops[i].clone(),
        None => loops.into_iter().next().unwrap_or_else(|| vec![edge]),
    }
}

/// Which way the edge leaves its point `p` (one of its ends).
fn leaving(out: &BuildOutput, e: usize, p: DVec3) -> Option<DVec3> {
    let x = out.edges.get(e)?;
    let pts = if x.fine.len() >= 2 { &x.fine } else { &x.points };
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let d = if pts[0].distance(p) < NEAR { pts[1] - pts[0] } else if pts[n - 1].distance(p) < NEAR { pts[n - 2] - pts[n - 1] } else { return None };
    (d.length() > 1e-12).then(|| d.normalize())
}

/// Select Tangency: the edge and those that run on from it smoothly.
pub fn select_tangency(out: &BuildOutput, edge: usize) -> Vec<usize> {
    let Some(solid) = out.edges.get(edge).map(|e| e.solid) else { return vec![] };
    let mut found = vec![edge];
    let mut todo = vec![edge];
    while let Some(e) = todo.pop() {
        let Some((a, b)) = ends(out, e) else { continue };
        for p in [a, b] {
            let Some(out_e) = leaving(out, e, p) else { continue };
            for (o, x) in out.edges.iter().enumerate() {
                if x.solid != solid || found.contains(&o) {
                    continue;
                }
                // Smooth where the other one goes on the way this one comes in.
                if leaving(out, o, p).is_some_and(|d| d.dot(out_e) < -0.9995) {
                    found.push(o);
                    todo.push(o);
                }
            }
        }
    }
    found.sort_unstable();
    found
}

/// The edges the open PropertyManager has chosen.
pub fn pm_edges(cad: &Cad) -> Vec<EdgeRef> {
    let Some(pm) = &cad.pm else { return vec![] };
    match &pm.draft {
        FeatureKind::Fillet { edges, .. } | FeatureKind::Chamfer { edges, .. } => edges.clone(),
        FeatureKind::Extra(e) => e.edges(),
        _ => vec![],
    }
}

/// Edges chosen now, in the PropertyManager or the selection.
pub fn chosen_edges(cad: &Cad) -> Vec<usize> {
    if cad.pm.is_some() {
        pm_edges(cad).iter().filter_map(|r| crate::scene::find_edge(cad, r)).collect()
    } else {
        cad.selection.iter().filter_map(|s| if let Sel::Edge(e) = s { Some(*e) } else { None }).collect()
    }
}

/// Add the edges to what is chosen: to the PropertyManager's box when one
/// is open, otherwise to the selection.
pub fn add_edges(cad: &mut Cad, edges: &[usize]) {
    let have = chosen_edges(cad);
    for &e in edges {
        if have.contains(&e) {
            continue;
        }
        if cad.pm.is_some() {
            crate::commands::pm_pick(cad, Sel::Edge(e));
        } else {
            cad.selection.push(Sel::Edge(e));
        }
    }
    cad.set_status(format!("{} edges selected", chosen_edges(cad).len()));
}

/// The Selection Filter toolbar near the top of the graphics area: shown
/// with F5, and while a filter is on.
pub fn window(ctx: &egui::Context, cad: &mut Cad, viewport: bevy::math::Rect) {
    if !cad.filter.visible() {
        return;
    }
    egui::Area::new("selection_filter".into()).fixed_pos(egui::pos2(viewport.min.x + 12.0, viewport.min.y + 48.0)).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| toolbar(ui, cad));
    });
}

/// The Selection Filter toolbar: a button with a picture for each filter.
pub fn toolbar(ui: &mut egui::Ui, cad: &mut Cad) {
    const SIZE: f32 = 18.0;
    let f = &mut cad.filter;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(egui::RichText::new("Selection Filter").size(12.0));
        ui.add_space(3.0);
        for (on, icon, tip) in [
            (&mut f.vertices, Icon::PickVertex, "Filter Vertices (V): only the ends of edges can be selected."),
            (&mut f.edges, Icon::PickEdge, "Filter Edges (E): only edges can be selected."),
            (&mut f.faces, Icon::PickFace, "Filter Faces (X): only faces can be selected."),
        ] {
            if icon_button(ui, icon, SIZE, None, *on, true, tip).clicked() {
                *on = !*on;
            }
        }
        ui.separator();
        let active = f.active();
        if icon_button(ui, Icon::FilterOff, SIZE, None, false, active, "Clear All Filters: anything can be selected.").clicked() && active {
            *f = Filter { shown: true, ..Default::default() };
        }
        if icon_button(ui, Icon::Cross, SIZE, None, false, true, "Close (F5): the filters go off as well.").clicked() {
            *f = Filter::default();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::sketch::*;
    use mendy_document::*;

    /// A block 40 × 20 × 10 with its four upright edges rounded.
    fn rounded() -> BuildOutput {
        let mut d = Document::new("t");
        let mut s = Sketch::new();
        let q = [DVec2::new(0., 0.), DVec2::new(40., 0.), DVec2::new(40., 20.), DVec2::new(0., 20.)].map(|x| s.add_point(x));
        for i in 0..4 {
            s.add_line(q[i], q[(i + 1) % 4], false);
        }
        let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
        d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 10., ..Default::default() } });
        let up = |x: f64, y: f64| EdgeRef { a: DVec3::new(x, y, 0.), b: DVec3::new(x, y, 10.), mid: DVec3::new(x, y, 5.) };
        d.add_feature(FeatureKind::Fillet { edges: vec![up(0., 0.), up(40., 0.), up(40., 20.), up(0., 20.)], faces: vec![], radius: 3.0, more: Default::default() });
        let o = mendy_kernel::Kernel::new().rebuild(&d, None);
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        o
    }

    fn top_edge(o: &BuildOutput, x: f64) -> usize {
        o.edges.iter().position(|e| e.points.iter().all(|p| (p.z - 10.).abs() < 1e-6) && (e.edge_ref().mid.x - x).abs() < 1e-6 && e.edge_ref().mid.y.abs() < 1e-6).expect("edge")
    }

    #[test]
    fn loop_and_tangency() {
        let o = rounded();
        let e = top_edge(&o, 20.0);
        // The top outline: 4 lines and 4 arcs, all tangent to each other.
        let t = select_tangency(&o, e);
        assert_eq!(t.len(), 8, "{t:?}");
        assert!(t.iter().all(|i| o.edges[*i].points.iter().all(|p| (p.z - 10.).abs() < 1e-6)));
        // The loop of the top face is the same edges.
        let top = o.faces.iter().position(|f| f.planar && f.normal.z > 0.9).unwrap();
        assert_eq!(select_loop(&o, e, Some(top), &[]), t);
        // On the front face: its four edges (top, bottom and two seams).
        let front = o.faces.iter().position(|f| f.planar && f.normal.y < -0.9).unwrap();
        let l = select_loop(&o, e, Some(front), &[]);
        assert_eq!(l.len(), 4, "{l:?}");
        // Asked again with that loop chosen: the other face's.
        assert_eq!(select_loop(&o, e, Some(front), &l), t);
    }

    #[test]
    fn filter_takes_what_is_on() {
        let mut f = Filter::default();
        assert!(f.takes_face() && f.takes_edge() && f.takes_other());
        f.edges = true;
        assert!(!f.takes_face() && f.takes_edge() && !f.takes_other() && !f.only_vertices());
        f = Filter { vertices: true, ..Default::default() };
        assert!(f.only_vertices() && !f.takes_edge());
        // A filter put on with its key shows the toolbar; F5 closes it then.
        assert!(f.visible());
        f.toggle();
        assert!(!f.visible() && f == Filter::default());
        f.toggle();
        assert!(f.visible() && !f.active());
    }
}

/// What a face is, for Select Other: its kind of surface, and in an
/// assembly the component it belongs to.
pub fn face_name(cad: &Cad, face: usize) -> String {
    let Some(f) = cad.out.faces.get(face) else { return "Face".into() };
    let kind = if f.planar {
        "Plane"
    } else if f.cone {
        "Cone"
    } else if f.ball.is_some() {
        "Sphere"
    } else if f.axis.is_some() {
        "Cylinder"
    } else {
        "Surface"
    };
    let owner = match &cad.asm {
        Some(a) if cad.in_assembly() => a.comp_of(&Sel::Face(face)).map(|c| a.a.comp_name(c)),
        _ => Some(cad.body_name(f.solid)),
    };
    match owner {
        Some(o) if !o.is_empty() => format!("Face ({kind}) @ {o}"),
        _ => format!("Face ({kind})"),
    }
}

/// Select Other: the faces under where the right-click menu was opened,
/// the hidden ones too. Pointing at one lights it; a click picks it as a
/// click in the view would (a command's box takes it).
pub fn select_other(ctx: &egui::Context, cad: &mut Cad) {
    let Some((at, faces)) = cad.select_other.clone() else { return };
    let mut chosen = None;
    let mut lit = None;
    let r = egui::Area::new("select_other".into()).fixed_pos(egui::pos2(at.x, at.y)).order(egui::Order::Foreground).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(200.0);
            ui.label(egui::RichText::new("Select Other").strong());
            ui.separator();
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for f in &faces {
                    let on = cad.is_selected(Sel::Face(*f));
                    let r = ui.selectable_label(on, face_name(cad, *f));
                    if r.hovered() {
                        lit = Some(*f);
                    }
                    if r.clicked() {
                        chosen = Some(*f);
                    }
                }
            });
        })
    });
    let outside = ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_latest_pos().is_some_and(|p| !r.response.rect.contains(p));
    if let Some(f) = lit {
        cad.hover = Some(Sel::Face(f));
    } else if cad.hover.is_some_and(|h| matches!(h, Sel::Face(x) if faces.contains(&x))) && ctx.pointer_latest_pos().is_some_and(|p| r.response.rect.contains(p)) {
        cad.hover = None;
    }
    if let Some(f) = chosen {
        cad.select_other = None;
        cad.hover = None;
        pick(cad, Sel::Face(f));
    } else if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        cad.select_other = None;
        cad.hover = None;
    }
}

/// A face taken as if it had been clicked in the view.
fn pick(cad: &mut Cad, s: Sel) {
    if cad.in_assembly() && cad.asm.as_ref().is_some_and(|a| a.editing.is_none()) {
        crate::assembly::pick_other(cad, s);
    } else if cad.pm.is_some() {
        crate::commands::pm_pick(cad, s);
    } else {
        cad.toggle_select(s, false);
    }
}
