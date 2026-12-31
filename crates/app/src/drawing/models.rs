//! Other models in a drawing besides its own, as SolidWorks has them: a
//! part of the assembly drawn, a part open in another window, or a part
//! file. Each is built with a kernel of its own; the kernels stay on the
//! thread of the window, as the document's own does.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mendy_document::drawing::ModelRef;
use mendy_document::*;
use mendy_kernel::{BuildOutput, Kernel};

use super::Dwg;
use crate::state::Cad;

/// One of them, as it is now.
pub struct Model {
    pub name: String,
    pub path: Option<String>,
    /// A part of the assembly drawn: its slot there.
    pub part: Option<u32>,
    pub doc: Document,
    pub out: BuildOutput,
    /// Bumped each time it is built.
    pub version: u64,
    /// Grams; 0 when some body has no material.
    pub mass: f64,
    built: bool,
}

/// What can be drawn, as the View Palette lists it.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// The drawing's own model.
    Own,
    /// One already in the drawing (or chosen before).
    Model(u32),
    /// A part of the assembly drawn, by its slot.
    AsmPart(u32),
    /// A part open in another window, by its place among the tabs.
    Tab(usize),
}

thread_local! {
    /// The kernels, by the window (tab) and the model.
    static KERNELS: RefCell<HashMap<(u64, u32), Kernel>> = RefCell::new(HashMap::new());
}

/// The kernel of model `id` of the drawing in window `tab`, once built.
pub fn with_kernel<R>(tab: u64, id: u32, f: impl FnOnce(&Kernel) -> R) -> Option<R> {
    KERNELS.with(|k| k.borrow().get(&(tab, id)).map(f))
}

/// The model's file, made whole against the folder of `base` (an
/// assembly's parts may be written relative to it).
fn full_path(p: &str, base: Option<&Path>) -> String {
    let path = PathBuf::from(p);
    match base {
        Some(b) if path.is_relative() => b.join(path).to_string_lossy().into_owned(),
        _ => p.to_string(),
    }
}

/// The part tabs (not the one in front), by their place among the tabs.
fn part_tabs(cad: &Cad) -> impl Iterator<Item = (usize, &Cad)> {
    cad.tabs.iter().enumerate().filter(|(_, t)| !t.home && t.asm.is_none()).map(|(i, t)| (i, t.as_ref()))
}

/// The part as it is now where it lives: in the assembly drawn, or in a
/// window it is open in.
fn live<'a>(cad: &'a Cad, name: &str, path: Option<&str>, part: Option<u32>) -> Option<&'a Document> {
    if let (Some(id), Some(a)) = (part, super::live_asm(cad)) {
        if let Some(s) = a.slot(id).filter(|s| s.sub.is_none() && s.doc.name == name) {
            return Some(&s.doc);
        }
    }
    let path = path?;
    part_tabs(cad).map(|(_, t)| t).find(|t| t.path.as_ref().is_some_and(|p| p.to_string_lossy() == path)).map(|t| &t.doc)
}

impl Dwg {
    /// The choices of the View Palette, with their names.
    pub fn choices(&self, cad: &Cad) -> Vec<(Choice, String)> {
        let own = super::live_asm(cad).map_or_else(|| cad.doc.name.clone(), |a| a.name.clone());
        let mut v = vec![(Choice::Own, own)];
        let mut seen: Vec<(String, Option<String>)> = vec![];
        for (id, m) in &self.models {
            v.push((Choice::Model(*id), m.name.clone()));
            seen.push((m.name.clone(), m.path.clone()));
        }
        let base = cad.path.as_deref().and_then(|p| p.parent());
        if let Some(a) = super::live_asm(cad) {
            for s in a.parts.iter().filter(|s| s.sub.is_none() && s.mirror_of.is_none()) {
                let path = s.path.as_deref().map(|p| full_path(p, base));
                if !seen.contains(&(s.doc.name.clone(), path.clone())) {
                    seen.push((s.doc.name.clone(), path));
                    v.push((Choice::AsmPart(s.id), s.doc.name.clone()));
                }
            }
        }
        for (i, t) in part_tabs(cad) {
            let path = t.path.as_ref().map(|p| p.to_string_lossy().into_owned());
            let main = path.is_some() && cad.path.as_ref().map(|p| p.to_string_lossy().into_owned()) == path;
            if !main && !seen.contains(&(t.doc.name.clone(), path.clone())) {
                seen.push((t.doc.name.clone(), path));
                v.push((Choice::Tab(i), t.doc.name.clone()));
            }
        }
        v
    }

    /// The model a choice stands for, made one of the drawing's when it is
    /// not yet: its number (0 the drawing's own).
    pub fn choose(&mut self, cad: &Cad, c: &Choice) -> Option<u32> {
        let base = cad.path.as_deref().and_then(|p| p.parent());
        let (name, path, part, doc) = match c {
            Choice::Own => return Some(0),
            Choice::Model(id) => return self.models.contains_key(id).then_some(*id),
            Choice::AsmPart(id) => {
                let s = super::live_asm(cad)?.slot(*id)?;
                (s.doc.name.clone(), s.path.as_deref().map(|p| full_path(p, base)), Some(*id), (*s.doc).clone())
            }
            Choice::Tab(i) => {
                let t = cad.tabs.get(*i)?;
                (t.doc.name.clone(), t.path.as_ref().map(|p| p.to_string_lossy().into_owned()), None, t.doc.clone())
            }
        };
        Some(self.add_model(name, path, part, doc))
    }

    /// A part read from a file.
    pub fn add_file(&mut self, path: Option<&Path>, doc: Document) -> u32 {
        let name = doc.name.clone();
        self.add_model(name, path.map(|p| p.to_string_lossy().into_owned()), None, doc)
    }

    fn add_model(&mut self, name: String, path: Option<String>, part: Option<u32>, doc: Document) -> u32 {
        // The same one again.
        if let Some((id, _)) = self.models.iter().find(|(_, m)| m.name == name && m.path == path) {
            return *id;
        }
        let id = self.d.next_model(self.models.keys().copied());
        self.models.insert(id, Model { name, path, part, doc, out: BuildOutput::default(), version: 0, mass: 0.0, built: false });
        id
    }

    /// A view of model `id` is put on the sheet: the drawing keeps it.
    pub fn keep_model(&mut self, id: u32) {
        if id == 0 || self.d.models.iter().any(|m| m.id == id) {
            return;
        }
        if let Some(m) = self.models.get(&id) {
            self.d.models.push(ModelRef { id, name: m.name.clone(), path: m.path.clone(), part: m.part });
        }
    }

    /// Copies of the models the drawing keeps, in its order, for its file.
    pub fn model_copies(&self) -> Vec<Document> {
        self.d.models.iter().map(|m| self.models.get(&m.id).map_or_else(|| Document::new(&m.name), |x| x.doc.clone())).collect()
    }

    /// The box around model `id` (0 the drawing's own).
    pub fn bbox(&self, cad: &Cad, id: u32) -> Option<(DVec3, DVec3)> {
        if id == 0 { cad.out.bbox } else { self.models.get(&id).and_then(|m| m.out.bbox) }
    }

    /// Bring the models up to date: those the drawing names are read (from
    /// where they live now, their file, or the copy in the drawing), those
    /// changed elsewhere taken again, and what changed built. True when
    /// something was built.
    pub fn build_models(&mut self, cad: &Cad) -> bool {
        for r in self.d.models.clone() {
            if self.models.contains_key(&r.id) {
                continue;
            }
            let file = || {
                let p = r.path.as_ref()?;
                let mut doc = Document::from_json(&std::fs::read_to_string(p).ok()?).ok()?;
                crate::bodies::refresh(&mut doc, Path::new(p).parent(), 0);
                Some(doc)
            };
            let doc = live(cad, &r.name, r.path.as_deref(), r.part).cloned().or_else(file).or_else(|| self.copies.remove(&r.id));
            let Some(doc) = doc else { continue };
            self.models.insert(r.id, Model { name: r.name.clone(), path: r.path.clone(), part: r.part, doc, out: BuildOutput::default(), version: 0, mass: 0.0, built: false });
        }
        // Changed in its window or in the assembly: looked at when the
        // document in front was rebuilt or came back.
        if self.synced != cad.out_version {
            self.synced = cad.out_version;
            for m in self.models.values_mut() {
                if let Some(d) = live(cad, &m.name, m.path.as_deref(), m.part) {
                    if *d != m.doc {
                        m.doc = d.clone();
                        m.built = false;
                    }
                }
            }
        }
        let tab = cad.tab_id;
        let mut built = false;
        for (id, m) in self.models.iter_mut().filter(|(_, m)| !m.built) {
            KERNELS.with(|k| {
                let mut k = k.borrow_mut();
                let kernel = k.entry((tab, *id)).or_insert_with(Kernel::new);
                let mut doc = m.doc.clone();
                let _ = doc.apply_equations();
                m.out = kernel.rebuild(&doc, None);
                let density = doc.material.as_ref().and_then(|name| mendy_document::extra::MATERIALS.iter().find(|x| x.0 == name).map(|x| x.1));
                let solids: Vec<f64> = kernel.body_props().iter().zip(&m.out.bodies).filter(|(_, b)| !b.surface).map(|(p, _)| p.volume).collect();
                m.mass = density.map_or(0.0, |d| solids.iter().sum::<f64>() * d * 1e-6);
            });
            m.built = true;
            m.version += 1;
            built = true;
        }
        // Kernels of drawings no longer open go.
        let open: Vec<u64> = cad.tabs.iter().map(|t| t.tab_id).chain(std::iter::once(tab)).collect();
        KERNELS.with(|k| k.borrow_mut().retain(|(t, id), _| open.contains(t) && (*t != tab || self.models.contains_key(id))));
        built
    }
}

/// A part file chosen with Browse… in the View Palette.
pub fn file_opened(cad: &mut Cad, file: crate::platform::Opened) {
    let Some(dwg) = cad.drawing.as_mut() else { return };
    match file.text.and_then(|s| Document::from_json(&s)) {
        Ok(mut doc) => {
            crate::bodies::refresh(&mut doc, file.path.as_deref().and_then(|p| p.parent()), 0);
            let id = dwg.add_file(file.path.as_deref(), doc);
            dwg.palette.model = id;
            dwg.palette.pics = None;
        }
        Err(e) => cad.set_status(format!("Open failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::layout::Owner;
    use crate::drawing::{Tool, layout, plot, ui};
    use mendy_document::drawing::{Kind, ViewKind};
    use serde_json::{Value, json};

    fn ok(cad: &mut Cad, k: &mut Kernel, tool: &str, args: Value) -> Value {
        let v = crate::mcp::perform(cad, k, tool, &args);
        assert!(v.get("isError").is_none(), "{tool}: {v}");
        v
    }

    /// The length of a long bar, 27 mm under it as its sketch has it, ran
    /// through the title block.
    #[test]
    fn the_dimensions_of_a_long_bar_keep_off_the_title_block() {
        let (mut cad, mut k) = (Cad { home: false, ..Cad::default() }, Kernel::new());
        let (c, k) = (&mut cad, &mut k);
        ok(c, k, "new_document", json!({ "kind": "part", "discard_changes": true }));
        ok(c, k, "box", json!({ "corner": [0, 0, 0], "size": [900, 63, 63] }));
        ok(c, k, "make_drawing", json!({ "paper": "A3" }));
        let mut dwg = c.drawing.take().unwrap();
        dwg.refresh(c, k);
        let sheet = dwg.d.sheet().clone();
        assert_eq!(sheet.items.len(), 3);
        // With some air around it.
        let block = ui::block_box(&sheet).map(|(l, h)| (l - DVec2::splat(3.0), h + DVec2::splat(3.0))).unwrap();
        let src = layout::Source { d: &dwg.d, views: &dwg.views, doc: &c.doc, out: &c.out, asm: crate::drawing::live_asm(c), mass: 0.0, format: false, models: &dwg.models };
        for i in &sheet.items {
            let mut laid = layout::Laid::default();
            layout::item(&src, &sheet, i, &mut laid);
            let mut seen = 0;
            for (_, l) in &laid.prims {
                let plot::Prim::Line { pts, .. } = l else { continue };
                let (lo, hi) = pts.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(a, b), q| (a.min(*q), b.max(*q)));
                assert!(lo.x > block.1.x || block.0.x > hi.x || lo.y > block.1.y || block.0.y > hi.y, "{lo} {hi} on {block:?}");
                seen += 1;
            }
            assert!(seen > 0);
        }
    }

    /// Rectangles that share a side are drawn, and make one body.
    #[test]
    fn rectangles_side_by_side_are_drawn() {
        let (mut cad, mut k) = (Cad { home: false, ..Cad::default() }, Kernel::new());
        let (c, k) = (&mut cad, &mut k);
        ok(c, k, "new_document", json!({ "kind": "part", "discard_changes": true }));
        ok(c, k, "create_sketch", json!({ "plane": "front", "entities": [
            { "type": "rectangle", "corner": [0, 0], "width": 30, "height": 40 },
            { "type": "rectangle", "corner": [30, 0], "width": 50, "height": 40 }] }));
        ok(c, k, "extrude", json!({ "sketch": "Sketch1", "depth": 25 }));
        assert_eq!((c.out.solid_count, c.out.faces.len(), c.out.edges.len()), (1, 6, 12));
    }

    /// Two plates, the top one with holes, as an assembly; its drawing
    /// shows the top plate alone too, a part from a file, and keeps copies.
    #[test]
    fn a_drawing_shows_a_part_of_its_assembly_and_other_parts() {
        let dir = std::env::temp_dir().join(format!("mendy-dwg-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let (mut cad, mut k) = (Cad { home: false, ..Cad::default() }, Kernel::new());
        let (c, k) = (&mut cad, &mut k);
        ok(c, k, "new_document", json!({ "kind": "part", "discard_changes": true }));
        ok(c, k, "box", json!({ "center": [0, 0, 4], "size": [60, 40, 8] }));
        ok(c, k, "hole", json!({ "positions": [[-20, 0, 8], [20, 0, 8]], "diameter": 5.5 }));
        ok(c, k, "save_document", json!({ "path": file("Top.mcpart") }));
        ok(c, k, "new_document", json!({ "kind": "part", "discard_changes": true }));
        ok(c, k, "box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
        ok(c, k, "save_document", json!({ "path": file("Base.mcpart") }));
        ok(c, k, "new_document", json!({ "kind": "assembly", "discard_changes": true }));
        ok(c, k, "insert_component", json!({ "path": file("Base.mcpart") }));
        ok(c, k, "insert_component", json!({ "path": file("Top.mcpart"), "position": [0, 0, 10], "fixed": true }));
        ok(c, k, "save_document", json!({ "path": file("Plates.mcasm") }));
        ok(c, k, "make_drawing", json!({ "dimensions": false }));
        let mut dwg = c.drawing.take().unwrap();
        // The View Palette offers the assembly and each of its parts.
        let choices = dwg.choices(c);
        let names: Vec<&str> = choices.iter().map(|x| x.1.as_str()).collect();
        assert!(names.contains(&"Top") && names.contains(&"Base"), "{names:?}");
        let top = choices.iter().find(|x| x.1 == "Top").unwrap().0.clone();
        let id = dwg.choose(c, &top).unwrap();
        assert!(id > 0);
        // Chosen again: the same one.
        assert_eq!(dwg.choose(c, &top), Some(id));
        // A view of it from the front (looking down its holes) and from the side.
        dwg.palette.model = id;
        let place = |dwg: &mut Dwg, c: &mut Cad, r: DVec3, u: DVec3, q: DVec2| {
            dwg.set_tool(Tool::View(r, u));
            ui::tool_click(dwg, c, q);
            dwg.d.sheet().views.last().unwrap().id
        };
        let face = place(&mut dwg, c, DVec3::X, DVec3::Y, DVec2::new(300.0, 120.0));
        let side = place(&mut dwg, c, DVec3::X, DVec3::Z, DVec2::new(300.0, 60.0));
        assert_eq!(dwg.d.models.len(), 1);
        assert_eq!(dwg.d.sheet().view(face).unwrap().model, id);
        dwg.refresh(c, k);
        let size = |dwg: &Dwg, v: u32| {
            let s = &dwg.views[&v];
            assert!(s.error.is_none(), "{:?}", s.error);
            s.p.hi - s.p.lo
        };
        // The plate alone: 8 high, where the assembly is 18.
        assert!((size(&dwg, side) - DVec2::new(60.0, 8.0)).length() < 1e-3, "{}", size(&dwg, side));
        let own = dwg.d.sheet().views.iter().find(|v| v.model == 0 && v.up == DVec3::Y && v.right == DVec3::X).map(|v| v.id);
        if let Some(own) = own {
            assert!(size(&dwg, own).y > 39.0);
        }
        // A section of it is of it too.
        let mut cut = dwg.d.new_view(ViewKind::Section { a: DVec2::new(0.0, -30.0), b: DVec2::new(0.0, 30.0), dir: DVec2::X, label: "Z".into(), path: vec![] }, Some(face), DVec3::Z, DVec3::Y, DVec2::new(380.0, 120.0));
        cut.free = true;
        let cut_id = cut.id;
        assert_eq!(cut.model, id);
        dwg.d.sheet_mut().views.push(cut);
        dwg.refresh(c, k);
        assert!(size(&dwg, cut_id).y > 39.0);
        // Its holes are called out from its own features.
        dwg.sel = vec![Owner::View(face)];
        ui::add_model_items(&mut dwg, c);
        assert!(dwg.d.sheet().items.iter().any(|i| i.view == Some(face) && matches!(i.kind, Kind::Callout { .. })), "{:?}", dwg.d.sheet().items);
        // A part from a file that is in the assembly too: the same model.
        let base_doc = Document::from_json(&std::fs::read_to_string(file("Base.mcpart")).unwrap()).unwrap();
        let from_file = dwg.add_file(Some(Path::new(&file("Base.mcpart"))), base_doc);
        let base = choices.iter().find(|x| x.1 == "Base").unwrap().0.clone();
        assert_eq!(dwg.choose(c, &base), Some(from_file));
        // Saved with a copy: read back from it when its file is gone.
        dwg.d.models[0].path = Some(file("Gone.mcpart"));
        dwg.d.models[0].part = None;
        let text = dwg.d.pack_all(&c.doc, None, dwg.model_copies());
        let (d, _, _, copies) = mendy_document::drawing::Drawing::unpack_all(&text).unwrap();
        let mut back = Dwg::new(d);
        back.copies = copies.into_iter().collect();
        back.refresh(c, k);
        assert_eq!(back.models[&id].doc.name, "Top");
        assert!((size(&back, side) - DVec2::new(60.0, 8.0)).length() < 1e-3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
