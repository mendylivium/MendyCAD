//! The 3D Printing workspace (Post Process ▸ 3D Printing), laid out as
//! OrcaSlicer's: the parts on the printer's bed, the presets and settings
//! beside them, and the slicer's toolpaths in the preview.
//!
//! The workspace is drawn on a render layer of its own: the camera looks at
//! that layer only while it is open, so the model and its lines step aside
//! without each system being told.

pub mod send;
pub mod slicer;
pub mod ui;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::gizmos::config::{GizmoConfigGroup, GizmoConfigStore};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use mendy_document::print::gcode::{Feature, Move};
use mendy_document::print::presets::{Kind, Library, Preset};
use mendy_document::print::{self as doc, Item, Plate, Source};
use crate::state::DisplayStyle;
use mendy_document::{DQuat, DVec3};

use crate::commands::KernelRes;
use crate::state::Cad;

/// The render layer of the workspace.
pub const LAYER: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Prepare,
    Preview,
}

/// What the toolpaths are colored by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorBy {
    Feature,
    Speed,
    Height,
    Width,
    Fan,
    Temp,
    Filament,
}

impl ColorBy {
    pub const ALL: [ColorBy; 7] = [ColorBy::Feature, ColorBy::Filament, ColorBy::Speed, ColorBy::Height, ColorBy::Width, ColorBy::Fan, ColorBy::Temp];

    pub fn name(self) -> &'static str {
        match self {
            ColorBy::Feature => "Line type",
            ColorBy::Speed => "Speed",
            ColorBy::Height => "Layer height",
            ColorBy::Width => "Line width",
            ColorBy::Fan => "Fan speed",
            ColorBy::Temp => "Temperature",
            ColorBy::Filament => "Filament",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            ColorBy::Speed => "mm/s",
            ColorBy::Height | ColorBy::Width => "mm",
            ColorBy::Fan => "%",
            ColorBy::Temp => "°C",
            ColorBy::Feature | ColorBy::Filament => "",
        }
    }

    pub fn index(self) -> usize {
        ColorBy::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }

    pub fn of(self, m: &Move) -> f32 {
        match self {
            ColorBy::Speed => m.speed,
            ColorBy::Height => m.height,
            ColorBy::Width => m.width,
            ColorBy::Fan => m.fan * 100.0,
            ColorBy::Temp => m.temp,
            ColorBy::Feature => 0.0,
            ColorBy::Filament => m.tool as f32,
        }
    }
}

/// What to do once slicing is done.
#[derive(Clone, Debug, PartialEq)]
pub enum After {
    Nothing,
    SaveGcode(std::path::PathBuf),
    /// Send to Printer: to the printer saved at this place.
    Send(usize),
}

/// The owner of the 3D Printing tab's workspace.
pub const TAB: &str = "3D Printing tab";

/// An object sent to the 3D Printing tab: its pieces as they are in the
/// model to each other, with their names.
pub struct Sent {
    pub name: String,
    pub pieces: Vec<(String, doc::Mesh)>,
    pub filament: usize,
    pub looks: BTreeMap<String, usize>,
}

/// Moving parts with the mouse.
#[derive(Clone, Debug)]
pub struct Drag {
    /// Where on the level of the grab the mouse was.
    pub from: DVec3,
    pub height: f64,
    pub moved: bool,
}

pub struct PrintWs {
    pub open: bool,
    /// The plate is seen in perspective (its own choice, on at first).
    pub perspective: bool,
    /// Which document it belongs to.
    pub owner: String,
    pub plate: Plate,
    /// The mesh of each source, as it is in the model.
    pub meshes: HashMap<Source, doc::Mesh>,
    /// Everything that can be put on the plate, with its name.
    pub sources: Vec<(Source, String)>,
    /// What the whole part or assembly ([`Source::Part`]) is made of: the
    /// bodies of a part, the components of an assembly but its hardware.
    pub whole: Vec<Source>,
    /// Of an assembly: its pieces are components rather than bodies.
    pub assembly: bool,
    pub lib: Library,
    pub stage: Stage,
    pub tab: doc::settings::Tab,
    pub advanced: bool,
    pub search: String,
    pub filter: String,
    pub selected: Vec<u32>,
    pub lay_face: bool,
    /// Lay on Face: the sides each part can stand on, for the plate's version.
    pub stand: Option<(u64, Vec<(u32, doc::StandFace)>)>,
    pub job: Option<slicer::Job>,
    pub after: After,
    pub sliced: Option<slicer::Sliced>,
    pub color_by: ColorBy,
    pub hidden: HashSet<Feature>,
    pub travel: bool,
    /// Layers shown, lowest and highest.
    pub layers: (usize, usize),
    /// Moves of the highest layer shown.
    pub moves: usize,
    /// Bumped when the parts change, to draw them again.
    pub version: u64,
    /// Bumped when the toolpaths are to be drawn again.
    pub path_version: u64,
    /// The ⚙ window of a preset.
    pub editor: Option<Kind>,
    pub save_name: String,
    pub missing: bool,
    /// The Send to Printer window, while it is open.
    pub send: Option<send::SendUi>,
    /// The Printer window of Device, while it is open.
    pub device: Option<send::DeviceUi>,
    /// The printer chosen as Device, watched while the workspace is open.
    pub watch: Option<send::Watch>,
    /// Sync from Printer: the spools being read, and the last ones read.
    pub reading: Option<send::Reading>,
    pub trays: Vec<send::Tray>,
    pub drag: Option<Drag>,
    pub menu: Option<(bevy_egui::egui::Pos2, Option<u32>)>,
    pub undo: Vec<Plate>,
    pub redo: Vec<Plate>,
    /// The plate changed since it was put back in the document.
    pub dirty: bool,
    /// Turn the view to the bed.
    pub fit: bool,
    /// Of the plate and settings now (to compare with what was sliced).
    pub key: u64,
    pub key_of: (u64, BTreeMap<String, String>, Vec<String>),
}

impl PrintWs {
    /// A workspace with nothing on its plate yet.
    pub fn blank(owner: String, plate: Plate, lib: Library) -> PrintWs {
        let mut ws = PrintWs {
            open: true,
            perspective: true,
            owner,
            plate,
            meshes: HashMap::new(),
            sources: vec![],
            whole: vec![],
            assembly: false,
            lib,
            stage: Stage::Prepare,
            tab: doc::settings::Tab::Quality,
            advanced: false,
            search: String::new(),
            filter: String::new(),
            selected: vec![],
            lay_face: false,
            stand: None,
            job: None,
            after: After::Nothing,
            sliced: None,
            color_by: ColorBy::Feature,
            hidden: HashSet::new(),
            travel: false,
            layers: (0, 0),
            moves: usize::MAX,
            version: 1,
            path_version: 1,
            editor: None,
            save_name: String::new(),
            missing: false,
            send: None,
            device: None,
            watch: None,
            reading: None,
            trays: vec![],
            drag: None,
            menu: None,
            undo: vec![],
            redo: vec![],
            dirty: false,
            fit: true,
            key: 0,
            key_of: (0, BTreeMap::new(), vec![]),
        };
        ws.open = true;
        ws
    }

    /// Is it the 3D Printing tab's (not a model's, as a program slices it)?
    pub fn is_tab(&self) -> bool {
        self.owner == TAB
    }

    /// From one bed to the next.
    pub fn pitch(&self) -> f64 {
        doc::bed_pitch(self.bed().0[0])
    }

    /// Where bed `k` starts along x.
    pub fn bed_x(&self, k: usize) -> f64 {
        k as f64 * self.pitch()
    }

    /// The bed worked on.
    pub fn active(&self) -> usize {
        self.plate.active.min(self.plate.bed_count() - 1)
    }

    /// The bed an item is on: the one its middle is over (or near, within
    /// half the gap between beds). None: on none.
    pub fn bed_of(&self, item: &Item) -> Option<usize> {
        let (lo, hi) = self.bounds(item)?;
        self.bed_at((lo + hi) / 2.0)
    }

    /// The bed a point of the model's space is over.
    pub fn bed_at(&self, c: DVec3) -> Option<usize> {
        let ([w, d, _], _) = self.bed();
        let pitch = doc::bed_pitch(w);
        let gap = pitch - w;
        let k = ((c.x + gap / 2.0) / pitch).floor();
        if k < 0.0 || k as usize >= self.plate.bed_count() || c.z > gap / 2.0 || c.z < -d - gap / 2.0 {
            return None;
        }
        Some(k as usize)
    }

    /// The items of the bed worked on, which are sliced.
    pub fn printed(&self) -> impl Iterator<Item = &Item> {
        let k = self.active();
        self.plate.items.iter().filter(move |i| self.bed_of(i) == Some(k))
    }

    /// Beds move with a bed of another size, and what is on them too.
    pub fn fix_pitch(&mut self) {
        let now = self.pitch();
        let was = self.plate.pitch;
        if was <= 0.0 {
            self.plate.pitch = now;
            return;
        }
        if (now - was).abs() < 1e-6 {
            return;
        }
        let gap = was - was / (1.0 + doc::BED_GAP);
        let moves: Vec<(u32, f64)> = self.plate.items.iter().filter_map(|i| {
            let (lo, hi) = self.bounds(i)?;
            let k = (((lo.x + hi.x) / 2.0 + gap / 2.0) / was).floor().max(0.0);
            Some((i.id, k * (now - was)))
        }).collect();
        for (id, dx) in moves {
            if let Some(i) = self.plate.item_mut(id) {
                i.pose.t.x += dx;
            }
        }
        self.plate.pitch = now;
        self.touch();
    }

    /// Puts an item where there is room: on bed `k`, else (something being
    /// there) on a new bed; too large for a bed, in the middle of it. That
    /// bed becomes the one worked on.
    pub fn place(&mut self, id: u32, k: usize) {
        let ([w, d, _], _) = self.bed();
        let Some((lo, hi)) = self.plate.item(id).and_then(|i| self.bounds(i)) else { return };
        let size = (hi.x - lo.x, hi.z - lo.z);
        let spot = |ws: &PrintWs, k: usize| {
            let x0 = ws.bed_x(k);
            let taken: Vec<[f64; 4]> = ws.plate.items.iter().filter(|i| i.id != id && ws.bed_of(i) == Some(k)).filter_map(|i| ws.bounds(i)).map(|(a, b)| [a.x - x0, -b.z, b.x - x0, -a.z]).collect();
            (taken.is_empty(), doc::free_spot(&taken, size, (w, d), 6.0))
        };
        let mut k = k.min(self.plate.bed_count() - 1);
        let (empty, mut at) = spot(self, k);
        if at.is_none() && !empty {
            // Room when the bed is arranged again, as Arrange does.
            if self.arrange_with(k, id) {
                self.plate.active = k;
                self.touch();
                return;
            }
            k = self.plate.bed_count();
            self.plate.beds = k + 1;
            at = spot(self, k).1;
        }
        let (x, y) = at.unwrap_or(((w - size.0) / 2.0, (d - size.1) / 2.0));
        let x0 = self.bed_x(k);
        if let Some(item) = self.plate.item_mut(id) {
            // Its front left corner (lowest x, highest z) to (x, y) on the bed.
            item.pose.t += DVec3::new(x0 + x - lo.x, 0.0, -y - hi.z);
        }
        self.plate.active = k;
        self.touch();
    }

    /// The items of bed `k` and item `id` arranged on that bed, if they
    /// all fit there; else nothing moves (false).
    fn arrange_with(&mut self, k: usize, id: u32) -> bool {
        let ([w, d, _], _) = self.bed();
        let ids: Vec<u32> = self.plate.items.iter().filter(|i| i.id == id || self.bed_of(i) == Some(k)).map(|i| i.id).collect();
        let outlines: Vec<(u32, (DVec3, DVec3))> = ids.iter().filter_map(|x| Some((*x, self.bounds(self.plate.item(*x)?)?))).collect();
        let mut items: Vec<Item> = outlines.iter().filter_map(|o| self.plate.item(o.0).cloned()).collect();
        {
            let mut pairs: Vec<(&mut Item, (DVec3, DVec3))> = items
                .iter_mut()
                .map(|i| {
                    let b = outlines.iter().find(|o| o.0 == i.id).map(|o| o.1).unwrap_or_default();
                    (i, b)
                })
                .collect();
            doc::arrange(&mut pairs, (w, d), 6.0);
        }
        let e = 1e-6;
        let fits = items.iter().all(|i| self.mesh(i).and_then(|m| m.placed(i).bounds()).is_some_and(|(a, b)| a.x >= -e && b.x <= w + e && b.z <= e && a.z >= -d - e));
        if !fits {
            return false;
        }
        let x0 = self.bed_x(k);
        for mut i in items {
            i.pose.t.x += x0;
            if let Some(x) = self.plate.item_mut(i.id) {
                *x = i;
            }
        }
        self.center_on(&ids, k);
        true
    }

    /// Another bed, after the others; it is the one worked on.
    pub fn add_bed(&mut self) {
        self.keep();
        self.plate.beds = self.plate.bed_count() + 1;
        self.plate.active = self.plate.beds - 1;
        self.fit = true;
        self.touch();
    }

    /// A bed taken away with what is on it; those after it move up.
    pub fn delete_bed(&mut self, k: usize) {
        let n = self.plate.bed_count();
        if n < 2 || k >= n {
            return;
        }
        self.keep();
        let pitch = self.pitch();
        let on: Vec<(u32, Option<usize>)> = self.plate.items.iter().map(|i| (i.id, self.bed_of(i))).collect();
        self.plate.items.retain(|i| !on.iter().any(|o| o.0 == i.id && o.1 == Some(k)));
        for (id, b) in on {
            if b.is_some_and(|b| b > k) && let Some(i) = self.plate.item_mut(id) {
                i.pose.t.x -= pitch;
            }
        }
        self.selected.retain(|id| self.plate.item(*id).is_some());
        self.plate.beds = n - 1;
        if self.plate.active > k || self.plate.active >= n - 1 {
            self.plate.active = self.plate.active.saturating_sub(1);
        }
        self.fit = true;
        self.touch();
    }

    /// Objects sent from a model put on the bed worked on (or new beds when
    /// it is full), as copies: each piece of the model a mesh of its own.
    pub fn receive(&mut self, sent: Vec<Sent>) -> Vec<u32> {
        self.keep();
        let mut next = self.meshes.keys().filter_map(|s| if let Source::Body(b) = s { Some(*b + 1) } else { None }).max().unwrap_or(0);
        let mut ids = vec![];
        for s in sent {
            let mut members = vec![];
            for (name, mesh) in s.pieces {
                let src = Source::Body(next);
                next += 1;
                self.meshes.insert(src.clone(), mesh);
                self.sources.push((src.clone(), name));
                members.push(src);
            }
            let source = match members.len() {
                0 => continue,
                1 => members.remove(0),
                _ => {
                    let mut mesh = doc::Mesh::default();
                    for m in &members {
                        mesh.append(&self.meshes[m]);
                    }
                    let g = Source::Group(members);
                    self.meshes.insert(g.clone(), mesh);
                    self.sources.push((g.clone(), s.name.clone()));
                    g
                }
            };
            let mut item = Item { id: self.plate.new_id(), name: s.name, source, pose: Default::default(), scale: 1.0, filament: s.filament.min(self.filament_count() - 1), looks: s.looks };
            if let Some(m) = self.meshes.get(&item.source) {
                doc::drop_to_bed(&mut item, m);
            }
            let id = item.id;
            self.plate.items.push(item);
            let k = self.active();
            self.place(id, k);
            ids.push(id);
        }
        self.selected = ids.clone();
        self.stage = Stage::Prepare;
        self.version += 1;
        self.touch();
        ids
    }

    pub fn preset(&self, kind: Kind) -> Option<&Preset> {
        let name = match kind {
            Kind::Machine => &self.plate.printer,
            Kind::Filament => &self.plate.filament,
            Kind::Process => &self.plate.process,
        };
        self.lib.find(kind, name)
    }

    /// The preset with the changes made to it.
    pub fn effective(&self, kind: Kind) -> Preset {
        let mut p = self.preset(kind).cloned().unwrap_or_else(|| Preset::new(kind, "", "", &[]));
        for (k, v) in &self.plate.changes {
            if doc::settings::find(k).is_some_and(|s| s.kind == kind) {
                p.set(k, v);
            }
        }
        p
    }

    /// The value of a setting now: changed, or the preset's.
    pub fn value(&self, key: &str) -> String {
        if let Some(v) = self.plate.changes.get(key) {
            return v.clone();
        }
        let kind = doc::settings::find(key).map_or(Kind::Process, |s| s.kind);
        self.preset(kind).and_then(|p| p.get(key)).unwrap_or_default()
    }

    /// The preset's own value.
    pub fn base(&self, key: &str) -> String {
        let kind = doc::settings::find(key).map_or(Kind::Process, |s| s.kind);
        self.preset(kind).and_then(|p| p.get(key)).unwrap_or_default()
    }

    pub fn set(&mut self, key: &str, value: String) {
        if self.base(key) == value {
            self.plate.changes.remove(key);
        } else {
            self.plate.changes.insert(key.to_string(), value);
        }
        self.dirty = true;
    }

    /// Bed size (width, depth, height) and the corner of its printable area.
    pub fn bed(&self) -> ([f64; 3], [f64; 2]) {
        let p = self.effective(Kind::Machine);
        let mut b = p.bed();
        if let Some(v) = self.plate.changes.get("printable_area") {
            let mut q = p.clone();
            q.values.insert("printable_area".into(), serde_json::Value::Array(v.split(',').map(|s| serde_json::Value::String(s.trim().into())).collect()));
            b = q.bed();
        }
        b
    }

    pub fn mesh(&self, item: &Item) -> Option<&doc::Mesh> {
        self.meshes.get(&item.source)
    }

    /// Lowest and highest corner of an item on the plate (model space).
    pub fn bounds(&self, item: &Item) -> Option<(DVec3, DVec3)> {
        self.mesh(item)?.placed(item).bounds()
    }

    /// Partly off its bed (or on none), or too tall for the printer.
    pub fn off_bed(&self, item: &Item) -> bool {
        let ([w, d, h], _) = self.bed();
        let Some((lo, hi)) = self.bounds(item) else { return false };
        let Some(k) = self.bed_at((lo + hi) / 2.0) else { return true };
        let x0 = self.bed_x(k);
        let e = 1e-3;
        lo.x < x0 - e || hi.x > x0 + w + e || hi.z > e || lo.z < -d - e || hi.y > h + e
    }

    /// Keeps the plate as it is, for Undo.
    pub fn keep(&mut self) {
        self.undo.push(self.plate.clone());
        if self.undo.len() > 50 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn touch(&mut self) {
        self.version += 1;
        self.dirty = true;
    }

    /// The filaments loaded in the printer put on the plate: each spool's
    /// preset (by its id, else the generic one of its type), color and slot.
    pub fn load_trays(&mut self, trays: &[send::Tray]) -> usize {
        let Some(machine) = self.preset(Kind::Machine).cloned() else { return 0 };
        let fallback = self.plate.filament.clone();
        let loaded: Vec<(String, String, i32)> = trays.iter().map(|t| (self.lib.filament_for(&machine, &t.id, &t.kind).map(|p| p.name.clone()).unwrap_or_else(|| fallback.clone()), t.colour.clone(), t.slot)).collect();
        if loaded.is_empty() {
            return 0;
        }
        self.keep();
        self.plate.set_loaded(&loaded);
        self.trays = trays.to_vec();
        self.touch();
        loaded.len()
    }

    /// The AMS slot each filament prints from: as read, else in order.
    pub fn ams_mapping(&self) -> Vec<i32> {
        (0..self.filament_count()).map(|i| self.plate.ams_slot(i).unwrap_or(i as i32)).collect()
    }

    /// Prints the parts with a filament (0: the first).
    pub fn set_filament(&mut self, ids: &[u32], n: usize) {
        if n >= self.filament_count() || ids.iter().all(|id| self.plate.item(*id).is_none_or(|i| i.filament == n)) {
            return;
        }
        self.keep();
        for i in self.plate.items.iter_mut().filter(|i| ids.contains(&i.id)) {
            i.filament = n;
        }
        self.touch();
    }

    pub fn undo(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(p) = from.pop() {
            to.push(std::mem::replace(&mut self.plate, p));
            self.selected.retain(|id| self.plate.item(*id).is_some());
            self.touch();
        }
    }

    /// The items of the bed worked on (and those on no bed) put side by
    /// side, the group in the middle of the bed.
    pub fn arrange(&mut self, only: Option<&[u32]>) {
        let ([w, d, _], _) = self.bed();
        let k = self.active();
        let outlines: Vec<(u32, (DVec3, DVec3))> = self.plate.items.iter().filter(|i| only.is_none_or(|o| o.contains(&i.id))).filter(|i| self.bed_of(i).is_none_or(|b| b == k)).filter_map(|i| Some((i.id, self.bounds(i)?))).collect();
        let mut items: Vec<Item> = self.plate.items.iter().filter(|i| outlines.iter().any(|o| o.0 == i.id)).cloned().collect();
        {
            let mut pairs: Vec<(&mut Item, (DVec3, DVec3))> = items.iter_mut().map(|i| {
                let b = outlines.iter().find(|o| o.0 == i.id).map(|o| o.1).unwrap_or_default();
                (i, b)
            }).collect();
            doc::arrange(&mut pairs, (w, d), 6.0);
        }
        for i in items {
            if let Some(x) = self.plate.item_mut(i.id) {
                *x = i;
            }
        }
        // The whole group in the middle.
        let ids: Vec<u32> = outlines.iter().map(|o| o.0).collect();
        self.center_on(&ids, k);
        self.touch();
    }

    /// Moved together so that their outline is in the middle of their bed
    /// (that of the first on one, else the one worked on).
    pub fn center(&mut self, ids: &[u32]) {
        let k = self.plate.items.iter().filter(|i| ids.contains(&i.id)).find_map(|i| self.bed_of(i)).unwrap_or(self.active());
        self.center_on(ids, k);
    }

    /// Moved together so that their outline is in the middle of bed `k`.
    pub fn center_on(&mut self, ids: &[u32], k: usize) {
        let ([w, d, _], _) = self.bed();
        let x0 = self.bed_x(k);
        let mut all: Option<(DVec3, DVec3)> = None;
        for i in self.plate.items.iter().filter(|i| ids.contains(&i.id)) {
            if let Some((a, b)) = self.bounds(i) {
                all = Some(all.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
            }
        }
        let Some((a, b)) = all else { return };
        let mid = (a + b) / 2.0;
        let shift = DVec3::new(x0 + w / 2.0 - mid.x, 0.0, -d / 2.0 - mid.z);
        for i in self.plate.items.iter_mut().filter(|i| ids.contains(&i.id)) {
            i.pose.t += shift;
        }
        self.touch();
    }

    /// Turned by `q` about its middle, and set down on the bed.
    pub fn turn(&mut self, id: u32, q: DQuat) {
        let Some(item) = self.plate.item(id) else { return };
        let Some(mesh) = self.meshes.get(&item.source).cloned() else { return };
        if let Some(item) = self.plate.item_mut(id) {
            doc::turn(item, &mesh, q);
        }
        self.touch();
    }

    /// Laid on the flat side it stands on best.
    pub fn orient(&mut self, id: u32) {
        let Some(item) = self.plate.item(id) else { return };
        let Some(mesh) = self.meshes.get(&item.source) else { return };
        if let Some(n) = doc::best_face_down(item, mesh) {
            self.turn(id, doc::lay_flat(n));
        }
    }

    pub fn scale(&mut self, id: u32, s: f64) {
        let Some(item) = self.plate.item(id) else { return };
        let Some(mesh) = self.meshes.get(&item.source).cloned() else { return };
        let Some((a, b)) = self.bounds(item) else { return };
        let mid = (a + b) / 2.0;
        if let Some(item) = self.plate.item_mut(id) {
            // About its middle: the middle stays where it is.
            let r = s.clamp(0.001, 1000.0) / item.scale;
            item.scale *= r;
            item.pose.t = mid + (item.pose.t - mid) * r;
            doc::drop_to_bed(item, &mesh);
        }
        self.touch();
    }

    /// Copies, beside each.
    pub fn copy(&mut self, ids: &[u32]) {
        let mut new = vec![];
        for id in ids {
            let Some(item) = self.plate.item(*id).cloned() else { continue };
            let w = self.bounds(&item).map_or(10.0, |(a, b)| b.x - a.x);
            let k = self.bed_of(&item).unwrap_or(self.active());
            let mut c = item.clone();
            c.id = self.plate.new_id();
            c.pose.t.x += w + 6.0;
            let cid = c.id;
            new.push(cid);
            self.plate.items.push(c);
            // No room beside it: where there is (on another bed if need be).
            let clash = self.plate.item(cid).is_some_and(|c| self.off_bed(c) || self.overlaps(c));
            if clash {
                self.place(cid, k);
            }
        }
        self.selected = new;
        self.touch();
    }

    /// Does its outline (on the bed) meet another item's?
    pub fn overlaps(&self, item: &Item) -> bool {
        let Some((a, b)) = self.bounds(item) else { return false };
        self.plate.items.iter().filter(|i| i.id != item.id).filter_map(|i| self.bounds(i)).any(|(c, d)| a.x < d.x && b.x > c.x && a.z < d.z && b.z > c.z)
    }

    pub fn delete(&mut self, ids: &[u32]) {
        self.plate.items.retain(|i| !ids.contains(&i.id));
        self.selected.retain(|id| !ids.contains(id));
        self.touch();
    }

    /// Puts sources on the plate, standing on the bed, and arranges them.
    pub fn add(&mut self, sources: &[Source]) {
        let mut added = vec![];
        for s in sources {
            let Some(mesh) = self.meshes.get(s) else { continue };
            let name = self.sources.iter().find(|x| x.0 == *s).map(|x| x.1.clone()).unwrap_or_default();
            let mut item = Item { id: self.plate.new_id(), name, source: s.clone(), pose: Default::default(), scale: 1.0, filament: 0, looks: Default::default() };
            doc::drop_to_bed(&mut item, mesh);
            added.push(item.id);
            self.plate.items.push(item);
        }
        if !added.is_empty() {
            self.arrange(None);
            self.selected = added;
        }
    }

    /// A part of several bodies (an assembly of several components): it
    /// can be printed whole or piece by piece.
    pub fn can_split(&self) -> bool {
        self.meshes.contains_key(&Source::Part) || self.plate.items.iter().any(|i| matches!(i.source, Source::Group(_)))
    }

    /// The bodies of a whole part, or the members of a group, as items of
    /// their own, turned and as large as it was, each standing on the bed.
    pub fn split(&mut self, ids: &[u32]) {
        let wholes: Vec<Item> = self.plate.items.iter().filter(|i| ids.contains(&i.id) && matches!(i.source, Source::Part | Source::Group(_))).cloned().collect();
        if wholes.is_empty() {
            return;
        }
        // Arranged on the bed they were on.
        if let Some(k) = wholes.iter().find_map(|w| self.bed_of(w)) {
            self.plate.active = k;
        }
        self.plate.items.retain(|i| !wholes.iter().any(|w| w.id == i.id));
        let mut new = vec![];
        for w in &wholes {
            let parts: Vec<Source> = match &w.source {
                Source::Group(m) => m.clone(),
                _ => self.whole.clone(),
            };
            for s in &parts {
                let Some(mesh) = self.meshes.get(s) else { continue };
                let name = self.sources.iter().find(|x| x.0 == *s).map_or(String::new(), |x| x.1.clone());
                let mut item = Item { id: self.plate.new_id(), name, source: s.clone(), ..w.clone() };
                doc::drop_to_bed(&mut item, mesh);
                new.push(item.id);
                self.plate.items.push(item);
            }
        }
        self.arrange(None);
        self.selected = new;
    }

    /// The whole part (assembly) in place of its bodies (components).
    pub fn whole(&mut self) {
        if !self.meshes.contains_key(&Source::Part) {
            return;
        }
        let whole = self.whole.clone();
        self.plate.items.retain(|i| !whole.contains(&i.source) && !matches!(i.source, Source::Group(_)));
        if !self.plate.items.iter().any(|i| i.source == Source::Part) {
            self.add(&[Source::Part]);
        }
        self.touch();
    }

    /// Items put together into one, placed as they are in the model to each
    /// other; the whole part (assembly) when that is all of it.
    pub fn join(&mut self, ids: &[u32]) {
        let picked: Vec<Item> = self.plate.items.iter().filter(|i| ids.contains(&i.id)).cloned().collect();
        if picked.len() < 2 {
            return;
        }
        if let Some(k) = picked.iter().find_map(|i| self.bed_of(i)) {
            self.plate.active = k;
        }
        let mut members: Vec<Source> = vec![];
        for s in picked.iter().flat_map(|i| match &i.source {
            Source::Group(m) => m.clone(),
            Source::Part => self.whole.clone(),
            s => vec![s.clone()],
        }) {
            if !members.contains(&s) {
                members.push(s);
            }
        }
        let Some(source) = together(&mut self.meshes, &mut self.sources, &self.whole, members) else { return };
        let Some(mesh) = self.meshes.get(&source) else { return };
        let name = self.sources.iter().find(|x| x.0 == source).map_or(String::new(), |x| x.1.clone());
        let mut item = Item { id: self.plate.new_id(), name, source, pose: Default::default(), scale: picked[0].scale, filament: picked[0].filament, looks: picked[0].looks.clone() };
        doc::drop_to_bed(&mut item, mesh);
        self.plate.items.retain(|i| !ids.contains(&i.id));
        let id = item.id;
        self.plate.items.push(item);
        self.arrange(None);
        self.selected = vec![id];
        self.touch();
    }

    /// The JSON of a preset with the changes, for the slicer.
    pub fn json(&self, kind: Kind) -> String {
        let p = self.preset(kind).cloned().unwrap_or_else(|| Preset::new(kind, "Mendy", "Generic", &[]));
        let mut changes = self.plate.changes.clone();
        // Orca's own defaults are poor for these: a slow flow and a cold bed.
        if kind == Kind::Filament && p.get("filament_max_volumetric_speed").is_none() && !changes.contains_key("filament_max_volumetric_speed") {
            changes.insert("filament_max_volumetric_speed".into(), "12".into());
        }
        if kind == Kind::Process && p.get("curr_bed_type").is_none() && !changes.contains_key("curr_bed_type") {
            changes.insert("curr_bed_type".into(), "Textured PEI Plate".into());
        }
        p.to_json(&changes)
    }

    /// How many filaments the plate has.
    pub fn filament_count(&self) -> usize {
        1 + self.plate.more_filaments.len()
    }

    /// The preset of a filament (0: the first).
    pub fn filament_preset(&self, i: usize) -> Option<&Preset> {
        let name = if i == 0 { &self.plate.filament } else { self.plate.more_filaments.get(i - 1)? };
        self.lib.find(Kind::Filament, name)
    }

    /// The color of a filament: given on the plate, else the preset's, else
    /// one of the palette.
    pub fn colour(&self, i: usize) -> [f32; 3] {
        let own = self.plate.colours.get(i).and_then(|c| doc::rgb_of(c));
        // A list is read as its items with commas: the first is this one's.
        let preset = || self.filament_preset(i).and_then(|p| p.get("filament_colour")).and_then(|v| v.split([',', ';']).next().and_then(doc::rgb_of));
        own.or_else(preset).unwrap_or_else(|| doc::rgb_of(doc::PALETTE[i % doc::PALETTE.len()]).unwrap_or([0.8; 3]))
    }

    pub fn set_colour(&mut self, i: usize, c: [f32; 3]) {
        if self.plate.colours.len() <= i {
            self.plate.colours.resize(i + 1, String::new());
        }
        self.plate.colours[i] = doc::hex_of(c);
    }

    /// The JSON of a filament for the slicer, with its color. The changes
    /// made in the settings are the first filament's.
    pub fn filament_json(&self, i: usize) -> String {
        let text = if i == 0 {
            self.json(Kind::Filament)
        } else {
            let p = self.filament_preset(i).cloned().unwrap_or_else(|| Preset::new(Kind::Filament, "Mendy", "Generic", &[]));
            let mut changes = BTreeMap::new();
            if p.get("filament_max_volumetric_speed").is_none() {
                changes.insert("filament_max_volumetric_speed".to_string(), "12".to_string());
            }
            p.to_json(&changes)
        };
        let Ok(serde_json::Value::Object(mut v)) = serde_json::from_str::<serde_json::Value>(&text) else { return text };
        v.insert("filament_colour".into(), serde_json::json!([doc::hex_of(self.colour(i))]));
        serde_json::to_string_pretty(&serde_json::Value::Object(v)).unwrap_or(text)
    }

    /// The filament of each item (0: the first), in the order of `stls`.
    pub fn filament_ids(&self) -> Vec<usize> {
        let n = self.filament_count();
        self.printed().filter(|i| self.mesh(i).is_some()).map(|i| if i.filament < n { i.filament } else { 0 }).collect()
    }

    /// The filament a color of an item's appearances is printed with: the
    /// one chosen for it in that item (or, in older files, for the plate),
    /// else a filament of that color (near enough). None: the item's own.
    pub fn look_filament(&self, item: &Item, c: [u8; 3]) -> Option<usize> {
        match self.look_chosen(item, c) {
            Some(f) if f == doc::PART_FILAMENT => None,
            Some(f) => Some(f),
            None => self.look_nearest(c),
        }
    }

    /// The filament chosen for a color of an item, `PART_FILAMENT` for the
    /// item's own (None: none chosen, or one no longer there).
    pub fn look_chosen(&self, item: &Item, c: [u8; 3]) -> Option<usize> {
        let n = self.filament_count();
        item.looks.get(&hex(c)).or_else(|| self.plate.looks.get(&hex(c))).copied().filter(|f| *f < n || *f == doc::PART_FILAMENT)
    }

    /// The filament of a color, near enough.
    fn look_nearest(&self, c: [u8; 3]) -> Option<usize> {
        let n = self.filament_count();
        let gap = |f: usize| {
            let k = self.colour(f);
            (0..3).map(|j| (k[j] * 255.0 - c[j] as f32).powi(2)).sum::<f32>().sqrt()
        };
        (0..n).map(|f| (f, gap(f))).filter(|x| x.1 < 60.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }

    /// The filament of each triangle of an item: its appearance's, else the item's.
    pub fn triangle_filaments(&self, item: &Item) -> Vec<usize> {
        self.mesh(item).map(|m| m.filaments(item, &|c| self.look_filament(item, c))).unwrap_or_default()
    }

    /// The colors of the appearances of the parts on the plate, each once.
    pub fn look_colors(&self) -> Vec<[u8; 3]> {
        let mut v: Vec<[u8; 3]> = self.plate.items.iter().filter_map(|i| self.mesh(i)).flat_map(|m| m.look_colors()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// Has the item faces of no appearance (printed with its own filament)?
    pub fn plain_faces(&self, item: &Item) -> bool {
        self.mesh(item).is_some_and(|m| m.looks.len() < m.triangles.len() || m.looks.iter().any(Option::is_none))
    }

    /// The filaments an item is printed with, each once: its own first when
    /// some of its faces have no appearance, then those of its colors.
    pub fn item_filaments(&self, item: &Item) -> Vec<usize> {
        let last = self.filament_count().max(1) - 1;
        let mut v = vec![];
        if self.plain_faces(item) || self.mesh(item).is_none() {
            v.push(item.filament.min(last));
        }
        for c in self.item_look_colors(item) {
            let f = self.look_filament(item, c).unwrap_or(item.filament).min(last);
            if !v.contains(&f) {
                v.push(f);
            }
        }
        v
    }

    /// The colors of the appearances of one item, each once.
    pub fn item_look_colors(&self, item: &Item) -> Vec<[u8; 3]> {
        self.mesh(item).map(|m| m.look_colors()).unwrap_or_default()
    }

    /// Prints a color of an item's appearances with filament `f` (None: the
    /// item's own).
    pub fn set_look_filament(&mut self, id: u32, c: [u8; 3], f: Option<usize>) {
        self.keep();
        // The plate's choice of older files becomes the item's own.
        let old = std::mem::take(&mut self.plate.looks);
        for i in &mut self.plate.items {
            for (k, v) in &old {
                i.looks.entry(k.clone()).or_insert(*v);
            }
        }
        if let Some(i) = self.plate.item_mut(id) {
            i.looks.insert(hex(c), f.unwrap_or(doc::PART_FILAMENT));
        }
        self.touch();
    }

    /// A filament for each color of the appearances that has none, of that
    /// color (all items, or the one `only`).
    pub fn add_look_filaments(&mut self) -> usize {
        self.add_look_filaments_of(None)
    }

    pub fn add_look_filaments_of(&mut self, only: Option<u32>) -> usize {
        let mut missing: Vec<[u8; 3]> = vec![];
        for i in self.plate.items.iter().filter(|i| only.is_none_or(|o| o == i.id)) {
            for c in self.item_look_colors(i) {
                if self.look_chosen(i, c).is_none() && self.look_filament(i, c).is_none() && !missing.contains(&c) {
                    missing.push(c);
                }
            }
        }
        if missing.is_empty() {
            return 0;
        }
        self.keep();
        let mut added = 0;
        for c in missing {
            if !self.plate.add_filament() {
                break;
            }
            let f = self.filament_count() - 1;
            self.plate.colours[f] = hex(c);
            // Found by its color in every item that has not chosen another.
            added += 1;
        }
        self.touch();
        added
    }

    /// Each item as a binary STL in the bed's axes, with the bed's corner;
    /// when some part is of several filaments (its appearances), every part
    /// as a 3MF with the filament of each triangle (a zip: it starts "PK",
    /// where an STL here starts with 80 zeros), as OrcaSlicer takes no
    /// filament per file with a 3MF among them.
    pub fn stls(&self) -> Vec<(String, Vec<u8>)> {
        let (_, origin) = self.bed();
        // The bed worked on, from its own corner.
        let x0 = self.bed_x(self.active());
        let items: Vec<&Item> = self.printed().collect();
        let filaments: Vec<Vec<usize>> = items.iter().map(|i| self.triangle_filaments(i)).collect();
        let several = items.iter().zip(&filaments).any(|(i, f)| f.iter().any(|f| *f != i.filament));
        items
            .iter()
            .zip(&filaments)
            .filter_map(|(i, f)| {
                let mut m = self.mesh(i)?.placed(i);
                // In the slicer's numbers: the printable area may not start at 0.
                for p in &mut m.points {
                    p.x += origin[0] - x0;
                    p.z -= origin[1];
                }
                Some((i.name.clone(), if several { m.three_mf_on_bed(i, f) } else { m.stl_on_bed() }))
            })
            .collect()
    }

    /// The plate and settings as they are now, as a number.
    pub fn key_now(&mut self) -> u64 {
        let mut names = vec![self.plate.printer.clone(), self.plate.process.clone(), self.active().to_string()];
        names.extend(self.plate.filaments());
        names.extend((0..self.filament_count()).map(|i| doc::hex_of(self.colour(i))));
        names.extend(self.filament_ids().iter().map(|i| i.to_string()));
        if self.key_of.0 == self.version && self.key_of.1 == self.plate.changes && self.key_of.2 == names {
            return self.key;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (n, stl) in self.stls() {
            n.hash(&mut h);
            stl.hash(&mut h);
        }
        for k in [Kind::Machine, Kind::Process] {
            self.json(k).hash(&mut h);
        }
        for i in 0..self.filament_count() {
            self.filament_json(i).hash(&mut h);
        }
        names.hash(&mut h);
        self.key = h.finish();
        self.key_of = (self.version, self.plate.changes.clone(), names);
        self.key
    }

    /// What was sliced is not what is on the plate now.
    pub fn stale(&mut self) -> bool {
        let k = self.key_now();
        self.sliced.as_ref().is_some_and(|s| s.key != k)
    }

    pub fn input(&mut self, slice: bool, project: Option<std::path::PathBuf>) -> slicer::Input {
        let key = self.key_now();
        let (_, origin) = self.bed();
        let n = self.filament_count();
        slicer::Input {
            stls: self.stls(),
            machine: self.json(Kind::Machine),
            process: self.json(Kind::Process),
            filaments: (0..n).map(|i| self.filament_json(i)).collect(),
            filament_ids: self.filament_ids(),
            colours: (0..n).map(|i| self.colour(i)).collect(),
            slice,
            gcode_3mf: matches!(self.after, After::Send(i) if send::saved().printers.get(i).is_some_and(|c| c.kind.wants_3mf())),
            project,
            origin,
            key,
            bed: self.active(),
        }
    }

    /// Takes what the slicer made; the folder of what it made before goes.
    pub fn take(&mut self, s: slicer::Sliced) {
        if s.gcode.is_none() {
            return;
        }
        if let Some(old) = self.sliced.take() {
            forget(&old);
        }
        let n = s.path.layers.len();
        self.layers = (0, n.saturating_sub(1));
        self.moves = usize::MAX;
        // Printed in more than one filament: shown in their colors, as the
        // slicers do; in one, by line type again.
        let several = s.tools.iter().fold(0u32, |a, b| a | b).count_ones() > 1;
        if several && self.color_by == ColorBy::Feature {
            self.color_by = ColorBy::Filament;
        } else if !several && self.color_by == ColorBy::Filament {
            self.color_by = ColorBy::Feature;
        }
        self.sliced = Some(s);
        self.stage = Stage::Preview;
        self.path_version += 1;
    }

    /// Moves of a layer.
    pub fn layer_moves(&self, l: usize) -> &[Move] {
        let Some(s) = &self.sliced else { return &[] };
        s.path.layers.get(l).map_or(&[], |x| &s.path.moves[x.start..x.end])
    }

    /// Where the nozzle is at the end of what is shown.
    pub fn nozzle(&self) -> Option<[f32; 3]> {
        let m = self.layer_moves(self.layers.1);
        let n = self.moves.min(m.len());
        // The whole layer: where it last laid plastic, as the end of a
        // print travels away from the part.
        let x0 = self.sliced_x() as f32;
        let at = |p: [f32; 3]| [p[0] + x0, p[1], p[2]];
        if n == m.len() && let Some(laid) = m.iter().rev().find(|m| m.feature != Feature::Travel) {
            return Some(at(laid.to));
        }
        m.get(n.checked_sub(1)?).map(|m| at(m.to))
    }

    /// Where the bed of what was sliced starts along x.
    pub fn sliced_x(&self) -> f64 {
        self.sliced.as_ref().map_or(0.0, |s| self.bed_x(s.bed))
    }
}

/// The folder of a slice, removed.
fn forget(s: &slicer::Sliced) {
    if let Some(dir) = s.gcode.as_ref().and_then(|g| g.parent()).and_then(|o| o.parent()) {
        if dir.to_string_lossy().contains("mendy-cad") {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

pub fn printing(cad: &Cad) -> bool {
    cad.print.as_ref().is_some_and(|p| p.open)
}

/// Post Process ▸ 3D Printing: these go on the plate (none: the whole
/// model, if the plate is empty). In a part they are all that is on it: the
/// whole part, or only some of its bodies.
pub fn request(cad: &mut Cad, sources: Vec<Source>) {
    cad.print_req = Some(sources);
    cad.context_menu = None;
}

/// The sources for bodies of the model: the body itself in a part, its
/// component in an assembly.
pub fn sources_of(cad: &Cad, bodies: &[usize]) -> Vec<Source> {
    let mut v: Vec<Source> = vec![];
    for b in bodies {
        let s = match cad.out.labels.get(*b) {
            Some(l) if cad.in_assembly() => Source::Component(l.comp),
            _ => Source::Body(*b),
        };
        if !v.contains(&s) {
            v.push(s);
        }
    }
    v
}

fn owner(cad: &Cad) -> String {
    let path = cad.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    if cad.in_assembly() {
        format!("asm:{}:{}", cad.asm.as_ref().map_or("", |a| a.a.name.as_str()), path)
    } else {
        format!("part:{}:{}", cad.doc.name, path)
    }
}

fn stored_plate(cad: &Cad) -> Option<Plate> {
    if cad.in_assembly() { cad.asm.as_ref()?.a.plate.clone() } else { cad.doc.plate.clone() }
}

fn store_plate(cad: &mut Cad, plate: Plate) {
    let asm = cad.in_assembly();
    match &mut cad.asm {
        Some(a) if asm => {
            if a.a.plate.as_ref() != Some(&plate) {
                a.a.plate = Some(plate);
                cad.dirty_file = true;
            }
        }
        _ => {
            if cad.doc.plate.as_ref() != Some(&plate) {
                cad.doc.plate = Some(plate);
                cad.dirty_file = true;
            }
        }
    }
}

/// Sends what was asked for to the 3D Printing tab once the model is built.
pub fn enter_system(mut cad: ResMut<Cad>, kernel: NonSend<KernelRes>) {
    // Another document came to the front (or none): the workspace closes.
    let tab = cad.bypass_change_detection().print_tab;
    let gone = !tab && cad.bypass_change_detection().print.as_ref().is_some_and(|w| w.open) && (cad.home || cad.in_drawing || owner(&cad) != cad.print.as_ref().map(|w| w.owner.clone()).unwrap_or_default());
    if gone {
        if let Some(w) = cad.print.as_mut() {
            if let Some(j) = &w.job {
                j.cancel();
            }
            w.job = None;
            w.open = false;
            w.watch = None;
        }
    }
    if cad.bypass_change_detection().print_req.is_none() {
        return;
    }
    if cad.lent || cad.needs_rebuild {
        return;
    }
    let want = cad.print_req.take().unwrap_or_default();
    if tab {
        cad.set_status("Parts come here from their own tab: right-click a body ▸ Post Process ▸ 3D Printing.");
        return;
    }
    if let Err(e) = post_process(&mut cad, &kernel.0, want) {
        cad.notice = Some(crate::import_ui::Notice { title: "3D Printing".into(), text: e, convert: None });
    }
}

/// Post Process ▸ 3D Printing in a model: what is asked for (none: the
/// whole model) goes to the 3D Printing tab, which comes to the front.
pub fn post_process(cad: &mut Cad, kernel: &mendy_kernel::Kernel, want: Vec<Source>) -> Result<(), String> {
    // Only what is asked for goes (a plate kept in the model by older
    // versions is not sent again; its presets are the tab's first ones).
    let kept = take_stored_plate(cad);
    let r = enter(cad, kernel, want);
    put_stored_plate(cad, kept.clone());
    r?;
    if let Some(src) = cad.print.take() {
        send_to_tab(cad, *src, kept);
    }
    Ok(())
}

fn take_stored_plate(cad: &mut Cad) -> Option<Plate> {
    if cad.in_assembly() { cad.asm.as_mut()?.a.plate.take() } else { cad.doc.plate.take() }
}

fn put_stored_plate(cad: &mut Cad, plate: Option<Plate>) {
    let asm = cad.in_assembly();
    match &mut cad.asm {
        Some(a) if asm => a.a.plate = plate,
        _ => cad.doc.plate = plate,
    }
}

/// The objects of a model's plate as copies, to send to the tab.
fn sent_of(src: &PrintWs) -> Vec<Sent> {
    let name_of = |s: &Source| src.sources.iter().find(|x| x.0 == *s).map_or(String::new(), |x| x.1.clone());
    src.plate
        .items
        .iter()
        .map(|i| {
            let members = match &i.source {
                Source::Group(m) => m.clone(),
                Source::Part => src.whole.clone(),
                s => vec![s.clone()],
            };
            let pieces = members.iter().filter_map(|s| Some((name_of(s), src.meshes.get(s)?.clone()))).collect();
            Sent { name: i.name.clone(), pieces, filament: i.filament, looks: i.looks.clone() }
        })
        .collect()
}

/// The 3D Printing tab, brought to the front (made when there is none).
/// False when the document in front cannot be kept aside for it.
fn to_tab(cad: &mut Cad, seed: impl FnOnce() -> Plate, lib: impl FnOnce() -> Library) -> bool {
    if cad.print_tab {
        return true;
    }
    if let Some(k) = cad.tabs.iter().position(|t| t.print_tab) {
        if !crate::tabs::keepable(cad) && !cad.home {
            return false;
        }
        let at = if cad.home { cad.tabs.len() } else { cad.tab_at.min(cad.tabs.len()) };
        crate::tabs::switch(cad, if k < at { k } else { k + 1 });
        return cad.print_tab;
    }
    if cad.home {
        crate::commands::reset_doc(cad);
    } else if !crate::tabs::keep_front(cad) {
        return false;
    }
    cad.print_tab = true;
    cad.doc = mendy_document::Document::new("3D Printing");
    cad.needs_rebuild = true;
    let mut plate = seed();
    plate.items.clear();
    (plate.beds, plate.active, plate.pitch, plate.next_id) = (0, 0, 0.0, 0);
    let lib = lib();
    fit_presets(&mut plate, &lib);
    cad.print = Some(Box::new(PrintWs::blank(TAB.into(), plate, lib)));
    true
}

/// What a model asked to print goes to the 3D Printing tab: on its bed
/// worked on, beside what is there, or on a new bed when that is full.
fn send_to_tab(cad: &mut Cad, src: PrintWs, kept: Option<Plate>) {
    let sent = sent_of(&src);
    let from = if cad.in_assembly() { cad.asm.as_ref().map(|a| a.a.name.clone()).unwrap_or_default() } else { cad.doc.name.clone() };
    let lib = src.lib.clone();
    let seed = kept.unwrap_or_else(|| src.plate.clone());
    if !to_tab(cad, || seed, || lib) {
        cad.set_status("Close what is open in this document first (a sketch or a command), then try again.");
        return;
    }
    let Some(ws) = cad.print.as_mut() else { return };
    let beds = ws.plate.bed_count();
    let n = ws.receive(sent).len();
    ws.fit = true;
    let k = ws.active() + 1;
    let more = if ws.plate.bed_count() > beds { " (a new bed: the others were full)" } else { "" };
    cad.dirty_file = true;
    cad.set_status(format!("{from}: {n} {} put on bed {k}{more}.", if n == 1 { "object" } else { "objects" }));
}

/// A 3D printing project (a 3MF saved by Mendy CAD) opens in the 3D
/// Printing tab. False when it is not one.
pub fn open_project(cad: &mut Cad, name: &str, path: Option<std::path::PathBuf>, bytes: &[u8]) -> bool {
    if !doc::project::is_project(bytes) {
        return false;
    }
    let project = match doc::project::read(bytes) {
        Ok(p) => p,
        Err(e) => {
            cad.notice = Some(crate::import_ui::Notice { title: "3D Printing".into(), text: e, convert: None });
            return true;
        }
    };
    // One 3D Printing tab: its changes are not thrown away for another.
    let open = cad.print_tab || cad.tabs.iter().any(|t| t.print_tab);
    let lib = || Library::load(slicer::own_presets().as_deref());
    if !to_tab(cad, Plate::default, lib) {
        cad.set_status("Close what is open in this document first (a sketch or a command), then open the project.");
        return true;
    }
    if open && cad.dirty_file {
        cad.notice = Some(crate::import_ui::Notice { title: "3D Printing".into(), text: format!("The 3D Printing tab has changes that are not saved. Save or close it first, then open {name}."), convert: None });
        return true;
    }
    let lib = cad.print.as_ref().map(|w| w.lib.clone()).unwrap_or_else(lib);
    let mut plate = project.plate;
    fit_presets(&mut plate, &lib);
    let mut ws = PrintWs::blank(TAB.into(), plate, lib);
    for (s, n, m) in project.pieces {
        ws.meshes.insert(s.clone(), m);
        ws.sources.push((s, n));
    }
    // Objects of several pieces: their mesh made again.
    let groups: Vec<(Source, String)> = ws.plate.items.iter().filter(|i| matches!(i.source, Source::Group(_))).map(|i| (i.source.clone(), i.name.clone())).collect();
    for (g, n) in groups {
        let Source::Group(members) = &g else { continue };
        if ws.meshes.contains_key(&g) || !members.iter().all(|m| ws.meshes.contains_key(m)) {
            continue;
        }
        let mut mesh = doc::Mesh::default();
        for m in members {
            mesh.append(&ws.meshes[m]);
        }
        ws.meshes.insert(g.clone(), mesh);
        ws.sources.push((g, n));
    }
    ws.plate.items.retain(|i| ws.meshes.contains_key(&i.source));
    ws.fit = true;
    cad.print = Some(Box::new(ws));
    cad.doc.name = name.strip_suffix(".3mf").or_else(|| name.strip_suffix(".3MF")).unwrap_or(name).to_string();
    cad.path = path;
    cad.dirty_file = false;
    cad.set_status(format!("Opened {name}."));
    true
}

/// Save (As) in the 3D Printing tab: the beds and what is on them, as a 3MF
/// that OrcaSlicer opens too.
pub fn save_project(cad: &mut Cad, save_as: bool) {
    let Some(ws) = cad.print.as_mut() else { return };
    let path = match cad.path.clone().filter(|p| !save_as && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("3mf"))) {
        Some(p) => p,
        None => {
            let Some(p) = crate::platform::save_path("3MF Project", "3mf", &cad.doc.name) else { return };
            p
        }
    };
    ws.fix_pitch();
    let mut pieces: Vec<(Source, String, &doc::Mesh)> = vec![];
    for i in &ws.plate.items {
        let members = match &i.source {
            Source::Group(m) => m.clone(),
            s => vec![s.clone()],
        };
        for m in members {
            if pieces.iter().any(|p| p.0 == m) {
                continue;
            }
            if let Some(mesh) = ws.meshes.get(&m) {
                let name = ws.sources.iter().find(|x| x.0 == m).map_or(String::new(), |x| x.1.clone());
                pieces.push((m, name, mesh));
            }
        }
    }
    let placed: Vec<doc::project::Placed> = ws.plate.items.iter().filter_map(|i| Some(doc::project::Placed { item: i, mesh: ws.mesh(i)?, bed: ws.bed_of(i) })).collect();
    let ([w, d, _], origin) = ws.bed();
    let bytes = doc::project::write(&ws.plate, &pieces, &placed, (w, d), origin, ws.pitch());
    match crate::platform::write_atomic(&path, bytes) {
        Ok(()) => {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                cad.doc.name = stem.to_string();
            }
            cad.set_status(format!("Saved {}", path.display()));
            cad.path = Some(path);
            cad.dirty_file = false;
        }
        Err(e) => cad.set_status(format!("Save failed: {e}")),
    }
}

pub fn enter(cad: &mut Cad, kernel: &mendy_kernel::Kernel, want: Vec<Source>) -> Result<(), String> {
    if cad.home || cad.in_drawing || cad.sketch.is_some() {
        return Err("Open a part or an assembly first.".into());
    }
    let bodies = kernel.mesh_bodies_faces(&|i| cad.body_name(i)).map_err(|_| "There is no solid body to print.".to_string())?;
    // The appearance of each face, as the model shows it: its color goes to
    // the slicer as the filament of that color.
    crate::looks::resolve(cad);
    let first_face = |body: usize| cad.out.faces.iter().position(|f| f.solid == body);
    let look_of = |body: usize, face: u32| -> Option<[u8; 3]> {
        let at = first_face(body)? + face as usize;
        (cad.out.faces.get(at)?.solid == body).then_some(())?;
        cad.looks.of(at).map(|a| a.color.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
    };
    let assembly = cad.in_assembly();
    let mut meshes: HashMap<Source, doc::Mesh> = HashMap::new();
    let mut sources: Vec<(Source, String)> = vec![];
    // What the whole is made of: all the bodies of a part, the components
    // of an assembly but its screws, nuts and bought parts.
    let mut whole: Vec<Source> = vec![];
    for (i, (b, faces)) in bodies.iter().enumerate() {
        if cad.out.bodies.get(i).is_some_and(|x| x.surface) || b.triangles.is_empty() {
            continue;
        }
        let (s, name) = match cad.out.labels.get(i) {
            Some(l) if assembly => (Source::Component(l.comp), cad.asm.as_ref().and_then(|a| a.a.comp(l.comp).map(|_| a.a.comp_name(l.comp))).unwrap_or_else(|| l.name.clone())),
            _ => (Source::Body(i), b.name.clone()),
        };
        let (edges, folds) = face_lines(&b.points, &b.triangles, faces);
        let looks: Vec<Option<[u8; 3]>> = faces.iter().map(|f| look_of(i, *f)).collect();
        // A part (assembly) is there as a whole too, its pieces where they are.
        let in_whole = !bought(cad, &s);
        if in_whole && !whole.contains(&s) {
            whole.push(s.clone());
        }
        for to in std::iter::once(s.clone()).chain(in_whole.then_some(Source::Part)) {
            let m = meshes.entry(to).or_default();
            let base = m.points.len();
            m.points.extend(b.points.iter().copied());
            m.triangles.extend(b.triangles.iter().map(|t| t.map(|k| k + base)));
            let tri0 = m.triangles.len() - b.triangles.len();
            m.edges.extend(edges.iter().map(|e| e.map(|k| k + base)));
            m.folds.extend(folds.iter().map(|&[p, q, s, t]| [p + base, q + base, s + tri0, t + tri0]));
            if looks.iter().any(Option::is_some) || !m.looks.is_empty() {
                m.looks.resize(m.triangles.len() - looks.len(), None);
                m.looks.extend(looks.iter().copied());
            }
        }
        if !sources.iter().any(|x| x.0 == s) {
            sources.push((s, name));
        }
    }
    if sources.is_empty() {
        return Err("There is no solid body to print.".into());
    }
    // With one body the part is that body (one component, the assembly).
    whole.sort_by_key(rank);
    let only = (whole.len() == 1).then(|| whole[0].clone());
    if whole.len() < 2 {
        meshes.remove(&Source::Part);
    } else {
        let name = match &cad.asm {
            Some(a) if assembly => a.a.name.clone(),
            _ => cad.doc.name.clone(),
        };
        sources.insert(0, (Source::Part, name));
    }
    let own = slicer::own_presets();
    let lib = Library::load(own.as_deref());
    let mut plate = stored_plate(cad).unwrap_or_default();
    fit_presets(&mut plate, &lib);
    let mut want = want;
    if let Some(b) = &only {
        for s in plate.items.iter_mut().map(|i| &mut i.source).chain(want.iter_mut()).filter(|s| **s == Source::Part) {
            *s = b.clone();
        }
    }
    // Several asked for together are one object, placed as they are in the
    // model to each other (a hinge printed in place stays a hinge); all the
    // bodies of a part (components of an assembly) are the whole.
    if want.len() > 1 && !want.contains(&Source::Part) {
        let mut members: Vec<Source> = vec![];
        for s in want.iter().flat_map(|s| match s {
            Source::Group(m) => m.clone(),
            s => vec![s.clone()],
        }) {
            if !members.contains(&s) {
                members.push(s);
            }
        }
        want = together(&mut meshes, &mut sources, &whole, members).into_iter().collect();
    }
    // The mesh of each group on the plate.
    let groups: Vec<Vec<Source>> = plate.items.iter().filter_map(|i| if let Source::Group(m) = &i.source { Some(m.clone()) } else { None }).collect();
    for m in groups {
        together(&mut meshes, &mut sources, &whole, m);
    }
    // Gone from the model: gone from the plate.
    plate.items.retain(|i| meshes.contains_key(&i.source));
    let key = owner(cad);
    let old = cad.print.take().filter(|w| w.owner == key);
    let mut ws = PrintWs::blank(key, plate, lib);
    ws.perspective = old.as_ref().map_or(true, |o| o.perspective);
    ws.meshes = meshes;
    ws.sources = sources;
    ws.whole = whole;
    ws.assembly = assembly;
    // What was sliced before is kept while it is still what is on the plate.
    if let Some(mut o) = old {
        if let Some(s) = o.sliced.take() {
            ws.layers = o.layers;
            ws.moves = o.moves;
            ws.color_by = o.color_by;
            ws.hidden = o.hidden;
            ws.advanced = o.advanced;
            ws.sliced = Some(s);
        }
    }
    // The whole part or some bodies (components) asked for: only these are
    // printed (Undo puts the others back).
    if !want.is_empty() && ws.plate.items.iter().any(|i| !want.contains(&i.source)) {
        ws.keep();
        ws.plate.items.retain(|i| want.contains(&i.source));
        ws.touch();
    }
    let missing: Vec<Source> = want.iter().filter(|s| !ws.plate.items.iter().any(|i| i.source == **s)).cloned().collect();
    if ws.plate.items.is_empty() && missing.is_empty() {
        // Screws, nuts and bought parts are not printed; Add Part still
        // puts them on. A part goes on whole.
        let all: Vec<Source> = match ws.meshes.contains_key(&Source::Part) {
            true => vec![Source::Part],
            false => ws.sources.iter().map(|s| s.0.clone()).filter(|s| !bought(cad, s)).collect(),
        };
        let all = if all.is_empty() { ws.sources.iter().map(|s| s.0.clone()).collect() } else { all };
        ws.add(&all);
    } else if !missing.is_empty() {
        ws.add(&missing);
    }
    ws.selected = ws.plate.items.iter().filter(|i| want.contains(&i.source)).map(|i| i.id).collect();
    if ws.stale() {
        if let Some(s) = ws.sliced.take() {
            forget(&s);
        }
    }
    ws.dirty = true;
    cad.print = Some(Box::new(ws));
    cad.selection.clear();
    cad.context_menu = None;
    // Starts looking for the slicer now, so that it is known by Slice.
    let _ = slicer::found();
    Ok(())
}

/// The plate's presets: its own when they are there, else the last ones
/// chosen, else generic ones.
fn fit_presets(plate: &mut Plate, lib: &Library) {
    let chosen = slicer::chosen();
    let pick = |kind: Kind, now: &str, last: &str, fallback: &str, machine: Option<&Preset>| -> String {
        for n in [now, last, fallback] {
            if !n.is_empty() && lib.find(kind, n).is_some_and(|p| machine.is_none_or(|m| p.fits(m))) {
                return n.to_string();
            }
        }
        lib.pick(kind, "", machine).map(|p| p.name.clone()).unwrap_or_default()
    };
    plate.printer = pick(Kind::Machine, &plate.printer, &chosen.printer, "Generic 220 mm (Marlin)", None);
    let m = lib.find(Kind::Machine, &plate.printer).cloned();
    plate.filament = pick(Kind::Filament, &plate.filament, &chosen.filament, "Generic PLA", m.as_ref());
    plate.process = pick(Kind::Process, &plate.process, &chosen.process, "0.20mm Standard @Generic", m.as_ref());
}

/// Pieces as one object, their mesh made when it is not there yet: one
/// piece is itself, all of the whole is the whole (`Source::Part`), others
/// a group. None when some piece has no mesh.
fn together(meshes: &mut HashMap<Source, doc::Mesh>, sources: &mut Vec<(Source, String)>, whole: &[Source], mut members: Vec<Source>) -> Option<Source> {
    members.sort_by_key(rank);
    members.dedup();
    if members.is_empty() || !members.iter().all(|s| meshes.contains_key(s)) {
        return None;
    }
    if members.len() == 1 {
        return members.pop();
    }
    if meshes.contains_key(&Source::Part) && members == whole {
        return Some(Source::Part);
    }
    let key = Source::Group(members.clone());
    if !meshes.contains_key(&key) {
        let mut mesh = doc::Mesh::default();
        for s in &members {
            mesh.append(&meshes[s]);
        }
        meshes.insert(key.clone(), mesh);
        let name = members.iter().map(|s| sources.iter().find(|x| x.0 == *s).map_or(String::new(), |x| x.1.clone())).collect::<Vec<_>>().join(" + ");
        sources.push((key.clone(), name));
    }
    Some(key)
}

/// The order of the members of a group, so that the same ones are the same
/// group.
fn rank(s: &Source) -> (u8, usize) {
    match s {
        Source::Part => (0, 0),
        Source::Body(b) => (1, *b),
        Source::Component(c) => (2, *c as usize),
        Source::Group(_) => (3, 0),
    }
}

/// A component that is not printed: hardware from the Toolbox, or a part
/// whose custom property "Purchased" says yes (as in a SolidWorks BOM).
fn bought(cad: &Cad, s: &Source) -> bool {
    let Source::Component(c) = s else { return false };
    let Some(a) = cad.asm.as_ref() else { return false };
    let Some(slot) = a.a.comp(*c).and_then(|c| a.a.slot(c.part)) else { return false };
    slot.hardware.is_some() || is_purchased(&slot.doc.props)
}

/// Whether custom properties mark a part as bought: "Purchased" set to
/// yes, true, 1 or x.
pub fn is_purchased(props: &[mendy_document::config::Prop]) -> bool {
    props.iter().any(|p| p.name.trim().eq_ignore_ascii_case("purchased") && matches!(p.value.trim().to_lowercase().as_str(), "yes" | "y" | "true" | "1" | "x"))
}

/// Back to the model; the plate stays in the document.
pub fn leave(cad: &mut Cad) {
    let Some(mut ws) = cad.print.take() else { return };
    if let Some(j) = &ws.job {
        j.cancel();
    }
    ws.job = None;
    ws.open = false;
    // The printer is not watched with the workspace closed.
    ws.watch = None;
    store_plate(cad, ws.plate.clone());
    cad.status.clear();
    let mut c = slicer::chosen();
    (c.printer, c.filament, c.process) = (ws.plate.printer.clone(), ws.plate.filament.clone(), ws.plate.process.clone());
    slicer::set_chosen(&c);
    cad.print = Some(ws);
    cad.view_requests.push(crate::commands::ViewRequest::Fit);
}

/// Puts the plate back in the document when it changed, so that it is saved.
pub fn keep_in_document(cad: &mut Cad) {
    let Some(ws) = cad.print.as_mut().filter(|w| w.open && w.dirty) else { return };
    ws.dirty = false;
    // The tab's plate is its own document, saved as a 3MF.
    if ws.is_tab() {
        cad.dirty_file = true;
        return;
    }
    let p = ws.plate.clone();
    store_plate(cad, p);
}

/// The middle of what is turned about while printing.
pub fn pivot(cad: &Cad) -> Option<Vec3> {
    let ws = cad.print.as_ref().filter(|w| w.open)?;
    let ([w, d, h], _) = ws.bed();
    let top = ws.plate.items.iter().filter_map(|i| ws.bounds(i)).map(|b| b.1.y).fold(0.0f64, f64::max).min(h);
    let x0 = ws.bed_x(ws.active());
    Some(Vec3::new((x0 + w / 2.0) as f32, top as f32 / 2.0, -d as f32 / 2.0))
}

pub fn to_v(p: DVec3) -> Vec3 {
    Vec3::new(p.x as f32, p.y as f32, p.z as f32)
}

/// A point of the bed (x, y, z up) in the model's space, as drawn.
pub fn bed_v(p: [f32; 3]) -> Vec3 {
    Vec3::new(p[0], p[2], -p[1])
}

// ---------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------

/// Lines of the workspace (the bed's grid, outlines, the nozzle).
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct PrintGizmos;

/// The edges of the parts on the plate, as the model's (Display Style).
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct PrintEdges;

/// Edges seen through what is in front of them (Hidden Lines Visible, Wireframe).
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct PrintHidden;

pub fn setup(mut store: ResMut<GizmoConfigStore>) {
    let (cfg, _) = store.config_mut::<PrintGizmos>();
    cfg.render_layers = RenderLayers::layer(LAYER);
    cfg.line.width = 1.2;
    let (cfg, _) = store.config_mut::<PrintEdges>();
    cfg.render_layers = RenderLayers::layer(LAYER);
    cfg.line.width = 1.4;
    // As the model's edges (scene.rs). More shows the edges behind a face
    // too: with the camera 50 m away, -0.0002 was about 7 mm.
    cfg.depth_bias = -0.00001;
    let (cfg, _) = store.config_mut::<PrintHidden>();
    cfg.render_layers = RenderLayers::layer(LAYER);
    cfg.line.width = 1.2;
    cfg.depth_bias = -1.0;
}

/// The lines of a body's triangles, `faces` saying the face of each: where
/// two faces meet or a face ends (its edges), and where two triangles of a
/// curved face meet (its folds, [point, point, triangle, triangle]).
fn face_lines(points: &[DVec3], triangles: &[[usize; 3]], faces: &[u32]) -> (Vec<[usize; 2]>, Vec<[usize; 4]>) {
    let mut by_edge: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (t, tri) in triangles.iter().enumerate() {
        for j in 0..3 {
            let (a, b) = (tri[j], tri[(j + 1) % 3]);
            by_edge.entry((a.min(b), a.max(b))).or_default().push(t);
        }
    }
    let face = |t: usize| faces.get(t).copied().unwrap_or(u32::MAX);
    let normal = |t: usize| {
        let p = triangles[t].map(|i| points[i]);
        (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero()
    };
    let (mut edges, mut folds) = (vec![], vec![]);
    for ((a, b), ts) in by_edge {
        match ts[..] {
            [s, t] if face(s) == face(t) => {
                // Flat across it: never an outline.
                if normal(s).dot(normal(t)) < 0.99999 {
                    folds.push([a, b, s, t]);
                }
            }
            _ => edges.push([a, b]),
        }
    }
    edges.sort();
    folds.sort();
    (edges, folds)
}

#[derive(Component)]
pub struct PlateMesh;

#[derive(Component)]
pub struct BedMesh;

#[derive(Component)]
pub struct PathChunk {
    pub layer: usize,
}

/// The highest layer, cut at the move slider.
#[derive(Component)]
pub struct PathCut;

/// The nozzle, where the toolpath shown ends.
#[derive(Component)]
pub struct NozzleMesh;

#[derive(Default)]
pub struct Seen {
    plate: u64,
    bed: Option<[u64; 4]>,
    path: u64,
    cut: Option<(u64, usize, usize, ColorBy, usize)>,
    path_mat: Option<Handle<StandardMaterial>>,
    style: Option<(ColorBy, usize)>,
}

const OFF: [f32; 3] = [0.92, 0.22, 0.2];

fn linear(c: [f32; 3], a: f32) -> [f32; 4] {
    let l = Color::srgba(c[0], c[1], c[2], a).to_linear();
    [l.red, l.green, l.blue, a]
}

fn plate_mesh(ws: &PrintWs, display: DisplayStyle) -> Mesh {
    // Hidden Lines: faces white under their edges, as the model's.
    let plain = matches!(display, DisplayStyle::HiddenRemoved | DisplayStyle::HiddenVisible);
    let look = crate::prefs::get();
    let (mut pos, mut nor, mut col) = (vec![], vec![], vec![]);
    for item in &ws.plate.items {
        let Some(m) = ws.mesh(item) else { continue };
        let m = m.placed(item);
        // As parts look in Mendy: its part color, the selection color when
        // picked, red off the bed (even when picked: its box shows that).
        let c = if ws.off_bed(item) {
            OFF
        } else if ws.selected.contains(&item.id) && !ws.lay_face {
            look.select
        } else {
            look.part
        };
        let c = linear(c, 1.0);
        // A face with an appearance: the color of the filament it is printed
        // with; the rest as parts look in Mendy.
        // A part of several colors: the faces printed with the part's own
        // filament in that filament's color, so the plate shows the print.
        let own = linear(ws.colour(item.filament.min(ws.filament_count().saturating_sub(1))), 1.0);
        let by_look: HashMap<[u8; 3], [f32; 4]> = m.look_colors().into_iter().map(|k| (k, ws.look_filament(item, k).map_or(own, |f| linear(ws.colour(f), 1.0)))).collect();
        let off = ws.off_bed(item);
        for (k, t) in m.triangles.iter().enumerate() {
            let p = t.map(|i| to_v(m.points[i]));
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            let c = match m.looks.get(k).copied().flatten().and_then(|l| by_look.get(&l)) {
                _ if plain && !off => [1.0; 4],
                Some(l) if !off => *l,
                // Its faces of no appearance: the part's filament too.
                None if !off && !by_look.is_empty() => own,
                _ => c,
            };
            for v in p {
                pos.push(v.to_array());
                nor.push(n.to_array());
                col.push(c);
            }
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    if pos.is_empty() {
        pos = vec![[0.0; 3]; 3];
        nor = vec![[0.0, 1.0, 0.0]; 3];
        col = vec![[0.0; 4]; 3];
    }
    let n = pos.len() as u32;
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    mesh.insert_indices(Indices::U32((0..n).collect()));
    mesh
}

/// The beds: dark slabs under y = 0, `pitch` apart.
fn beds_mesh(w: f32, d: f32, n: usize, pitch: f32) -> Mesh {
    let (top, bottom) = (-0.06f32, -3.0f32);
    let (mut pos, mut nor, mut idx): (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>) = (vec![], vec![], vec![]);
    for k in 0..n.max(1) {
        let x0 = k as f32 * pitch;
        let c = |x: f32, y: f32, z: f32| [x0 + x, y, z];
        let quads: [([[f32; 3]; 4], [f32; 3]); 5] = [
            ([c(0.0, top, 0.0), c(w, top, 0.0), c(w, top, -d), c(0.0, top, -d)], [0.0, 1.0, 0.0]),
            ([c(0.0, bottom, 0.0), c(w, bottom, 0.0), c(w, top, 0.0), c(0.0, top, 0.0)], [0.0, 0.0, 1.0]),
            ([c(w, bottom, -d), c(0.0, bottom, -d), c(0.0, top, -d), c(w, top, -d)], [0.0, 0.0, -1.0]),
            ([c(0.0, bottom, -d), c(0.0, bottom, 0.0), c(0.0, top, 0.0), c(0.0, top, -d)], [-1.0, 0.0, 0.0]),
            ([c(w, bottom, 0.0), c(w, bottom, -d), c(w, top, -d), c(w, top, 0.0)], [1.0, 0.0, 0.0]),
        ];
        for (q, nrm) in quads {
            let b = pos.len() as u32;
            pos.extend(q);
            nor.extend([nrm; 4]);
            idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    mesh.insert_indices(Indices::U32(idx));
    mesh
}

/// How tall the nozzle is drawn, and where its label points to (mm).
pub const NOZZLE_HEIGHT: f32 = 14.0;
pub const NOZZLE_SIDE: [f32; 2] = [4.0, 4.6];

/// A hot end's nozzle as made (an M6 one): a cone to the tip, a hexagon for
/// the wrench, a thread above. Its tip at the origin, Y up; flat faces.
fn nozzle_mesh() -> Mesh {
    let mut thread = vec![(2.6, 6.6)];
    let mut y = 6.6;
    while y < NOZZLE_HEIGHT - 0.6 {
        thread.extend([(3.0, y + 0.15), (3.0, y + 0.35), (2.7, y + 0.5)]);
        y += 0.5;
    }
    thread.extend([(2.7, NOZZLE_HEIGHT), (1.0, NOZZLE_HEIGHT)]);
    // (radius, height) up the outside of each piece, and its sides.
    let pieces: [(Vec<(f32, f32)>, usize); 3] = [
        (vec![(0.25, 0.0), (0.55, 0.0), (1.9, 2.0), (2.6, 2.6)], 48),
        // 7 mm across the flats.
        (vec![(2.6, 2.6), (4.04, 2.6), (4.04, 6.6), (2.6, 6.6)], 6),
        (thread, 48),
    ];
    let (mut pos, mut nor, mut idx) = (vec![], vec![], vec![]);
    for (profile, sides) in pieces {
        let at = |(r, y): (f32, f32), k: usize| {
            let a = std::f32::consts::TAU * k as f32 / sides as f32 + std::f32::consts::FRAC_PI_6;
            Vec3::new(r * a.cos(), y, r * a.sin())
        };
        for w in profile.windows(2) {
            for k in 0..sides {
                let q = [at(w[0], k), at(w[0], k + 1), at(w[1], k + 1), at(w[1], k)];
                let n = (q[1] - q[0]).cross(q[3] - q[0]).try_normalize().or_else(|| (q[2] - q[1]).cross(q[0] - q[1]).try_normalize()).unwrap_or(Vec3::Y);
                let b = pos.len() as u32;
                pos.extend(q.map(|v| v.to_array()));
                nor.extend([n.to_array(); 4]);
                idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
            }
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    mesh.insert_indices(Indices::U32(idx));
    mesh
}

/// Blue to red, through cyan, green and yellow.
pub fn ramp(t: f32) -> [f32; 3] {
    const STOPS: [[f32; 3]; 5] = [[0.04, 0.17, 0.83], [0.0, 0.75, 0.9], [0.1, 0.8, 0.25], [0.98, 0.85, 0.1], [0.9, 0.1, 0.08]];
    let t = t.clamp(0.0, 1.0) * 4.0;
    let i = (t.floor() as usize).min(3);
    let f = t - i as f32;
    let (a, b) = (STOPS[i], STOPS[i + 1]);
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

/// The color of a line as the toolpaths are colored now.
pub fn color_of(by: ColorBy, range: (f32, f32), m: &Move, colours: &[[f32; 3]]) -> [f32; 3] {
    match by {
        ColorBy::Feature => m.feature.color(),
        ColorBy::Filament => colours.get(m.tool as usize).copied().unwrap_or([0.7; 3]),
        _ => {
            let span = (range.1 - range.0).max(1e-6);
            ramp((by.of(m) - range.0) / span)
        }
    }
}

/// Lines laid, as ridges: a top edge and two side edges at half height,
/// shaded from the top. Several meshes when they are many.
fn path_meshes(moves: &[Move], by: ColorBy, range: (f32, f32), hidden: &HashSet<Feature>, colours: &[[f32; 3]]) -> Vec<Mesh> {
    const CHUNK: usize = 10_000;
    let laid: Vec<&Move> = moves.iter().filter(|m| m.feature != Feature::Travel && !hidden.contains(&m.feature)).collect();
    let mut out = vec![];
    for part in laid.chunks(CHUNK) {
        let mut pos: Vec<[f32; 3]> = Vec::with_capacity(part.len() * 6);
        let mut col: Vec<[f32; 4]> = Vec::with_capacity(part.len() * 6);
        let mut idx: Vec<u16> = Vec::with_capacity(part.len() * 12);
        for m in part {
            let (a, b) = (bed_v(m.from), bed_v(m.to));
            let d = b - a;
            let side = d.cross(Vec3::Y).normalize_or_zero() * (m.width * 0.5).max(0.05);
            if side == Vec3::ZERO {
                continue;
            }
            let h = m.height.max(0.02);
            let top = Vec3::Y * 0.0;
            let mid = Vec3::Y * (-h * 0.5);
            let c = color_of(by, range, m, colours);
            let bright = linear(c, 1.0);
            let dark = linear([c[0] * 0.55, c[1] * 0.55, c[2] * 0.55], 1.0);
            let base = pos.len() as u16;
            for p in [a, b] {
                pos.push((p + top).to_array());
                pos.push((p + mid + side).to_array());
                pos.push((p + mid - side).to_array());
                col.extend([bright, dark, dark]);
            }
            // Top-left and top-right faces, both ways round.
            let (t0, l0, r0, t1, l1, r1) = (base, base + 1, base + 2, base + 3, base + 4, base + 5);
            idx.extend([t0, l0, l1, t0, l1, t1, t0, t1, r1, t0, r1, r0]);
        }
        if pos.is_empty() {
            continue;
        }
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
        mesh.insert_indices(Indices::U16(idx));
        out.push(mesh);
    }
    out
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync(
    mut commands: Commands,
    cad: Res<Cad>,
    mut seen: Local<Seen>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    cams: Query<(Entity, Option<&RenderLayers>), With<crate::camera::CadCamera>>,
    mut plate: Query<(Entity, &Mesh3d, &mut Visibility), (With<PlateMesh>, Without<BedMesh>, Without<PathChunk>, Without<PathCut>)>,
    bed: Query<(Entity, &Mesh3d), (With<BedMesh>, Without<PlateMesh>)>,
    mut chunks: Query<(Entity, &PathChunk, &mut Visibility), (Without<PlateMesh>, Without<PathCut>)>,
    cut: Query<Entity, With<PathCut>>,
    mut nozzle: Query<(&mut Transform, &mut Visibility), (With<NozzleMesh>, Without<PlateMesh>, Without<PathChunk>)>,
) {
    let ws = cad.print.as_ref().filter(|w| w.open);
    let on = ws.is_some();
    // The camera sees the workspace's layer while it is open. Checked each
    // frame: the splash and the start page set it too. Seeing nothing (none)
    // is theirs to undo.
    let want = RenderLayers::layer(if on { LAYER } else { 0 });
    for (c, l) in &cams {
        let now = l.cloned().unwrap_or_default();
        if now != RenderLayers::none() && now != want {
            commands.entity(c).insert(want.clone());
        }
    }
    let Some(ws) = ws else { return };
    let layer = RenderLayers::layer(LAYER);
    // The nozzle: brass, seen through, at the end of what is shown.
    let tip = ws.nozzle().filter(|_| ws.stage == Stage::Preview);
    match nozzle.single_mut() {
        Ok((mut t, mut vis)) => {
            let want = if tip.is_some() { Visibility::Inherited } else { Visibility::Hidden };
            if *vis != want {
                *vis = want;
            }
            if let Some(p) = tip.map(bed_v).filter(|p| *p != t.translation) {
                t.translation = p;
            }
        }
        Err(_) => {
            let brass = StandardMaterial { base_color: Color::srgba(0.80, 0.53, 0.25, 0.55), metallic: 0.6, perceptual_roughness: 0.32, reflectance: 0.5, alpha_mode: AlphaMode::Blend, double_sided: true, cull_mode: None, ..default() };
            commands.spawn((Mesh3d(meshes.add(nozzle_mesh())), MeshMaterial3d(mats.add(brass)), Transform::from_translation(tip.map(bed_v).unwrap_or_default()), layer.clone(), Visibility::Hidden, NozzleMesh));
        }
    }
    // The beds.
    let ([w, d, _], _) = ws.bed();
    let size = [w.to_bits(), d.to_bits(), ws.plate.bed_count() as u64, ws.pitch().to_bits()];
    if seen.bed != Some(size) {
        seen.bed = Some(size);
        let m = beds_mesh(w as f32, d as f32, ws.plate.bed_count(), ws.pitch() as f32);
        match bed.single() {
            Ok((_, h)) => {
                if let Some(mut x) = meshes.get_mut(&h.0) {
                    *x = m;
                }
            }
            Err(_) => {
                commands.spawn((
                    Mesh3d(meshes.add(m)),
                    MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::srgb(0.26, 0.27, 0.29), perceptual_roughness: 0.8, reflectance: 0.2, ..default() })),
                    Transform::IDENTITY,
                    layer.clone(),
                    BedMesh,
                ));
            }
        }
    }
    // The parts.
    let showing_parts = ws.stage == Stage::Prepare || ws.sliced.is_none();
    // Lay on Face shows the parts in their own color, under its sides.
    let plate_key = (ws.version * 2 + ws.lay_face as u64) * 8 + cad.display as u64;
    match plate.single_mut() {
        Ok((_, h, mut vis)) => {
            if seen.plate != plate_key {
                seen.plate = plate_key;
                if let Some(mut x) = meshes.get_mut(&h.0) {
                    *x = plate_mesh(ws, cad.display);
                }
            }
            let want = if showing_parts && cad.display != DisplayStyle::Wireframe { Visibility::Inherited } else { Visibility::Hidden };
            if *vis != want {
                *vis = want;
            }
        }
        Err(_) => {
            seen.plate = plate_key;
            commands.spawn((
                Mesh3d(meshes.add(plate_mesh(ws, cad.display))),
                MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.5, reflectance: 0.35, double_sided: true, cull_mode: None, ..default() })),
                Transform::IDENTITY,
                layer.clone(),
                PlateMesh,
            ));
        }
    }
    // The toolpaths, one entity a layer, shown by the layer slider.
    let mat = seen.path_mat.get_or_insert_with(|| mats.add(StandardMaterial { base_color: Color::WHITE, unlit: true, double_sided: true, cull_mode: None, ..default() })).clone();
    let hidden_key = ws.hidden.iter().map(|f| 1usize << (*f as usize)).sum::<usize>();
    let style = (ws.color_by, hidden_key);
    let range = ws.sliced.as_ref().and_then(|s| s.ranges.get(ws.color_by.index()).copied()).unwrap_or((0.0, 1.0));
    if seen.path != ws.path_version || seen.style != Some(style) {
        seen.path = ws.path_version;
        seen.style = Some(style);
        seen.cut = None;
        for (e, _, _) in &chunks {
            commands.entity(e).despawn();
        }
        if let Some(s) = &ws.sliced {
            // On the bed that was sliced.
            let on = Transform::from_translation(Vec3::X * ws.sliced_x() as f32);
            for (l, layer_of) in s.path.layers.iter().enumerate() {
                for m in path_meshes(&s.path.moves[layer_of.start..layer_of.end], ws.color_by, range, &ws.hidden, &s.colours) {
                    commands.spawn((Mesh3d(meshes.add(m)), MeshMaterial3d(mat.clone()), on, layer.clone(), Visibility::Hidden, PathChunk { layer: l }));
                }
            }
        }
        return;
    }
    let preview = ws.stage == Stage::Preview;
    let (lo, hi) = ws.layers;
    let top_moves = ws.layer_moves(hi).len();
    let cut_top = ws.moves < top_moves;
    for (_, c, mut vis) in &mut chunks {
        let show = preview && c.layer >= lo && c.layer <= hi && !(cut_top && c.layer == hi);
        let want = if show { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
    }
    // The highest layer up to the move slider.
    let want_cut = (preview && cut_top).then_some((ws.path_version, hi, ws.moves, ws.color_by, hidden_key));
    if seen.cut != want_cut {
        seen.cut = want_cut;
        for e in &cut {
            commands.entity(e).despawn();
        }
        if want_cut.is_some() {
            let m = ws.layer_moves(hi);
            let colours = ws.sliced.as_ref().map(|s| s.colours.clone()).unwrap_or_default();
            let on = Transform::from_translation(Vec3::X * ws.sliced_x() as f32);
            for mesh in path_meshes(&m[..ws.moves.min(m.len())], ws.color_by, range, &ws.hidden, &colours) {
                commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(mat.clone()), on, layer.clone(), PathCut));
            }
        }
    }
}

/// The bed's grid and edges, outlines of what is picked, the nozzle.
pub fn draw(cad: Res<Cad>, vi: Res<crate::view::ViewInfo>, mut g: Gizmos<PrintGizmos>, mut edges: Gizmos<PrintEdges>, mut hidden: Gizmos<PrintHidden>) {
    let Some(ws) = cad.print.as_ref().filter(|w| w.open) else { return };
    // The parts' edges, as the model's Display Style shows them.
    if (ws.stage == Stage::Prepare || ws.sliced.is_none()) && cad.display != DisplayStyle::Shaded {
        // Over the dark bed a wireframe is drawn light.
        let c = if cad.display == DisplayStyle::Wireframe { Color::srgb(0.86, 0.88, 0.92) } else { crate::prefs::edge() };
        let eye = vi.eye.map(|e| vi.target - vi.forward() * e);
        for item in &ws.plate.items {
            let Some(m) = ws.mesh(item) else { continue };
            let at = |k: usize| to_v(doc::placed(item, m.points[k]));
            // The outlines of round faces as they are seen now.
            let facing = |t: usize, on: Vec3| {
                let p = m.triangles[t].map(|i| at(i));
                let n = (p[1] - p[0]).cross(p[2] - p[0]);
                n.dot(eye.map_or(vi.forward(), |e| on - e)) < 0.0
            };
            let outline = m.folds.iter().filter_map(|f| {
                let (a, b) = (at(f[0]), at(f[1]));
                (facing(f[2], a) != facing(f[3], a)).then_some([a, b])
            });
            for [a, b] in m.edges.iter().map(|e| e.map(at)).chain(outline) {
                match cad.display {
                    DisplayStyle::Wireframe => hidden.line(a, b, c),
                    DisplayStyle::HiddenVisible => {
                        hidden.line(a, b, c.with_alpha(0.3));
                        edges.line(a, b, c);
                    }
                    _ => edges.line(a, b, c),
                }
            }
        }
    }
    let ([w, d, h], _) = ws.bed();
    let (w, d, h) = (w as f32, d as f32, h as f32);
    let y = -0.04;
    let minor = Color::srgb(0.36, 0.37, 0.40);
    let major = Color::srgb(0.5, 0.51, 0.55);
    let several = ws.plate.bed_count() > 1;
    for k in 0..ws.plate.bed_count() {
        let x0 = ws.bed_x(k) as f32;
        let mut x = 0.0;
        while x <= w + 1e-3 {
            let c = if (x as i32) % 50 == 0 { major } else { minor };
            g.line(Vec3::new(x0 + x, y, 0.0), Vec3::new(x0 + x, y, -d), c);
            x += 10.0;
        }
        let mut z = 0.0;
        while z <= d + 1e-3 {
            let c = if (z as i32) % 50 == 0 { major } else { minor };
            g.line(Vec3::new(x0, y, -z), Vec3::new(x0 + w, y, -z), c);
            z += 10.0;
        }
        // The space the printer can reach, faintly; the bed worked on
        // outlined in blue when there are several.
        let on = several && k == ws.active();
        let edge = if on { Color::srgba(0.2, 0.55, 1.0, 0.9) } else { Color::srgba(0.3, 0.35, 0.45, 0.35) };
        for (a, b) in [((0.0, 0.0), (w, 0.0)), ((w, 0.0), (w, -d)), ((w, -d), (0.0, -d)), ((0.0, -d), (0.0, 0.0))] {
            g.line(Vec3::new(x0 + a.0, h, a.1), Vec3::new(x0 + b.0, h, b.1), edge);
            g.line(Vec3::new(x0 + a.0, 0.0, a.1), Vec3::new(x0 + a.0, h, a.1), edge);
            if on {
                g.line(Vec3::new(x0 + a.0, 0.05, a.1), Vec3::new(x0 + b.0, 0.05, b.1), edge);
            }
        }
        // The front: an arrow under the bed's front edge.
        g.line(Vec3::new(x0 + w / 2.0 - 8.0, y, 4.0), Vec3::new(x0 + w / 2.0, y, 10.0), major);
        g.line(Vec3::new(x0 + w / 2.0 + 8.0, y, 4.0), Vec3::new(x0 + w / 2.0, y, 10.0), major);
    }
    if ws.stage == Stage::Prepare || ws.sliced.is_none() {
        for item in &ws.plate.items {
            let picked = ws.selected.contains(&item.id);
            let off = ws.off_bed(item);
            if !picked && !off {
                continue;
            }
            let Some((a, b)) = ws.bounds(item) else { continue };
            let c = if off { Color::srgb(0.9, 0.15, 0.1) } else { Color::srgb(0.2, 0.5, 1.0) };
            let (a, b) = (to_v(a), to_v(b));
            g.cube(Transform::from_translation((a + b) / 2.0).with_scale((b - a).max(Vec3::splat(0.01))), c);
        }
        return;
    }
    if ws.travel {
        let m = ws.layer_moves(ws.layers.1);
        let c = Color::srgba(0.2, 0.3, 0.9, 0.8);
        let on = Vec3::X * ws.sliced_x() as f32;
        for t in m[..ws.moves.min(m.len())].iter().filter(|m| m.feature == Feature::Travel) {
            g.line(bed_v(t.from) + on, bed_v(t.to) + on, c);
        }
    }
}

/// The view turned to the bed from the front, a little above it.
pub fn bed_view(ws: &PrintWs, vp: Vec2) -> (Vec3, Quat, f32) {
    let ([w, d, h], _) = ws.bed();
    let rot = Quat::from_rotation_x(-32f32.to_radians());
    let top = ws.plate.items.iter().filter_map(|i| ws.bounds(i)).map(|b| b.1.y).fold(10.0f64, f64::max).min(h) as f32;
    let x0 = ws.bed_x(ws.active()) as f32;
    let (t, s) = crate::camera::fit_scale(Vec3::new(x0, 0.0, -d as f32), Vec3::new(x0 + w as f32, top, 0.0), rot, vp);
    (t, rot, s * 1.08)
}

/// The item under the mouse and where the ray meets it.
pub fn pick(ws: &PrintWs, vi: &crate::view::ViewInfo, s: Vec2) -> Option<(u32, DVec3, DVec3)> {
    let (o, d) = vi.ray(s);
    let back = vi.eye.unwrap_or(1e5);
    let o = o - d * back;
    let mut best: Option<(u32, f32, Vec3)> = None;
    for item in &ws.plate.items {
        let Some(m) = ws.mesh(item) else { continue };
        let m = m.placed(item);
        for t in &m.triangles {
            let p = t.map(|i| to_v(m.points[i]));
            if let Some(k) = crate::view::ray_tri(o, d, p[0], p[1], p[2]) {
                if k > 0.0 && best.is_none_or(|b| k < b.1) {
                    best = Some((item.id, k, (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero()));
                }
            }
        }
    }
    let (id, k, n) = best?;
    let at = o + d * k;
    Some((id, DVec3::new(at.x as f64, at.y as f64, at.z as f64), DVec3::new(n.x as f64, n.y as f64, n.z as f64)))
}

/// Where the mouse ray meets the level y = `height`.
pub fn on_level(vi: &crate::view::ViewInfo, s: Vec2, height: f64) -> Option<DVec3> {
    let (o, d) = vi.ray(s);
    if d.y.abs() < 1e-6 {
        return None;
    }
    let k = (height as f32 - o.y) / d.y;
    let p = o + d * k;
    Some(DVec3::new(p.x as f64, height, p.z as f64))
}

/// Slices from a program (MCP): the plate as it is in the document (or all
/// bodies), with presets and settings, waiting for the slicer.
pub fn slice_now(cad: &mut Cad, kernel: &mendy_kernel::Kernel, printer: Option<&str>, filament: Option<&str>, process: Option<&str>, settings: &BTreeMap<String, String>, save: Option<std::path::PathBuf>) -> Result<serde_json::Value, String> {
    let was_open = printing(cad);
    if !was_open {
        enter(cad, kernel, vec![])?;
    }
    let ws = cad.print.as_mut().ok_or("No plate.")?;
    for (kind, name) in [(Kind::Machine, printer), (Kind::Filament, filament), (Kind::Process, process)] {
        if let Some(n) = name {
            if ws.lib.find(kind, n).is_none() {
                return Err(format!("There is no {} preset named \"{n}\".", kind.title().to_lowercase()));
            }
            match kind {
                Kind::Machine => ws.plate.printer = n.into(),
                Kind::Filament => ws.plate.filament = n.into(),
                Kind::Process => ws.plate.process = n.into(),
            }
        }
    }
    for (k, v) in settings {
        if doc::settings::find(k).is_none() && ws.base(k).is_empty() {
            return Err(format!("\"{k}\" is not a setting known here."));
        }
        ws.set(k, v.clone());
    }
    ws.dirty = true;
    let s = slicer::wait().ok_or("OrcaSlicer is not installed (or was not found). Install it, or choose it in Options ▸ 3D Printing.")?;
    let input = ws.input(true, None);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let told = std::sync::Mutex::new(String::new());
    let r = slicer::run(&s, input, &stop, &told)?;
    let stats = r.stats.clone().unwrap_or_default();
    let layers = r.path.layers.len();
    let gcode = r.gcode.clone();
    if let (Some(to), Some(g)) = (&save, &gcode) {
        std::fs::copy(g, to).map_err(|e| format!("Cannot save {}: {e}", to.display()))?;
    }
    let ws = cad.print.as_mut().ok_or("No plate.")?;
    ws.take(r);
    let items: Vec<serde_json::Value> = ws.plate.items.iter().map(|i| serde_json::json!({"name": i.name, "off_bed": ws.off_bed(i)})).collect();
    let out = serde_json::json!({
        "printer": ws.plate.printer, "filament": ws.plate.filament, "process": ws.plate.process,
        "objects": items,
        "time": stats.time_text(), "seconds": stats.seconds.round(),
        "filament_g": (stats.grams * 100.0).round() / 100.0, "filament_m": (stats.length / 10.0).round() / 100.0,
        "cost": (stats.cost * 100.0).round() / 100.0, "layers": layers,
        "gcode": save.map(|p| p.display().to_string()),
    });
    keep_in_document(cad);
    if !was_open {
        leave(cad);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use mendy_document::config::Prop;

    #[test]
    fn purchased_parts_are_known_by_their_property() {
        let p = |n: &str, v: &str| Prop { name: n.into(), value: v.into() };
        assert!(super::is_purchased(&[p("Purchased", "Yes")]));
        assert!(super::is_purchased(&[p("Vendor", "Xunlong"), p(" purchased ", "true")]));
        assert!(!super::is_purchased(&[p("Purchased", "No")]));
        assert!(!super::is_purchased(&[p("Vendor", "Xunlong")]));
        assert!(!super::is_purchased(&[]));
    }
}

/// "#RRGGBB".
fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}
