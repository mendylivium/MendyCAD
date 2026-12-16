//! 3D printing (Post Process): what is on the build plate of a part or an
//! assembly, the presets it is printed with, and what the slicer made.
//!
//! The slicer itself is OrcaSlicer, run as a program of its own (its command
//! line): the presets here use its names for every setting, and its G-code
//! and statistics are read back for the preview.
//!
//! The plate lies in the model's space, its top at y = 0: a point of the bed
//! (x, y, z up) is (x, z, -y) in the model, so what is up in the model is up
//! on the printer and its front faces the front of the printer.

pub mod gcode;
pub mod opc;
pub mod presets;
pub mod project;
pub mod settings;

use std::collections::BTreeMap;

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

use crate::assembly::Pose;

/// What is printed, where, and with which presets.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plate {
    /// Names of the presets chosen (printer, filament, process).
    pub printer: String,
    pub filament: String,
    pub process: String,
    /// Settings changed from the presets: OrcaSlicer's key, and its value
    /// as text ("0.2", "15%", "1").
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub changes: BTreeMap<String, String>,
    pub items: Vec<Item>,
    #[serde(default)]
    pub next_id: u32,
    /// Filaments after the first (an AMS, or colors changed by hand):
    /// names of their presets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_filaments: Vec<String>,
    /// The color of each filament ("#RRGGBB"), the first one's first; empty
    /// or missing: the preset's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colours: Vec<String>,
    /// Bambu Lab: the AMS slot of each filament (unit * 4 + tray, 254 the
    /// external spool, -1 not known), as read from the printer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ams: Vec<i32>,
    /// The filament each color of the model's appearances is printed with
    /// ("#RRGGBB" to 0 the first). A color not here takes the filament of
    /// its color, if there is one; else the part's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub looks: BTreeMap<String, usize>,
    /// How many beds there are (0 is one, as in files before several).
    /// They lie side by side along x, `pitch` apart; an item is on the
    /// bed its middle is over.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub beds: usize,
    /// The bed worked on: what is added goes there, and it is sliced.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub active: usize,
    /// From one bed to the next (mm) when the items were placed: they move
    /// with their beds when the printer (its bed) changes.
    #[serde(default, skip_serializing_if = "is_nought")]
    pub pitch: f64,
}

/// One object on the plate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub source: Source,
    /// From where it is in the model to where it is on the plate: turned
    /// about the model's origin, then moved.
    pub pose: Pose,
    #[serde(default = "one")]
    pub scale: f64,
    /// Which filament it is printed with: 0 is the first.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub filament: usize,
    /// The filament each color of its appearances is printed with
    /// ("#RRGGBB" to 0 the first). A color not here: the plate's (files
    /// before colors were chosen per part), else a filament of that color,
    /// else the item's.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub looks: BTreeMap<String, usize>,
}

fn one() -> f64 {
    1.0
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_nought(x: &f64) -> bool {
    *x == 0.0
}

/// The gap between beds side by side, as a part of a bed's width (as
/// OrcaSlicer leaves between its plates).
pub const BED_GAP: f64 = 0.2;

/// From one bed to the next, for beds `width` wide.
pub fn bed_pitch(width: f64) -> f64 {
    width * (1.0 + BED_GAP)
}

/// Where an outline `size` (x, y on the bed) fits on a bed `bed` among the
/// outlines `taken` ([x0, y0, x1, y1] on the bed), `gap` from them and from
/// the edges when there is room: its front left corner, the spot nearest
/// the middle of the bed. None when it does not fit.
pub fn free_spot(taken: &[[f64; 4]], size: (f64, f64), bed: (f64, f64), gap: f64) -> Option<(f64, f64)> {
    let (w, d) = size;
    if w > bed.0 + 1e-9 || d > bed.1 + 1e-9 {
        return None;
    }
    let step = (bed.0.max(bed.1) / 120.0).max(1.0);
    let span = |room: f64, len: f64| -> Vec<f64> {
        let (lo, hi) = (gap.min((room - len) / 2.0).max(0.0), (room - len - gap).max((room - len) / 2.0));
        let mut v = vec![];
        let mut x = lo;
        while x < hi {
            v.push(x);
            x += step;
        }
        v.push(hi);
        v.push((room - len) / 2.0);
        v
    };
    let (xs, ys) = (span(bed.0, w), span(bed.1, d));
    let mid = (bed.0 / 2.0, bed.1 / 2.0);
    let mut spots: Vec<(f64, f64)> = xs.iter().flat_map(|x| ys.iter().map(move |y| (*x, *y))).collect();
    let far = |p: &(f64, f64)| (p.0 + w / 2.0 - mid.0).powi(2) + (p.1 + d / 2.0 - mid.1).powi(2);
    spots.sort_by(|a, b| far(a).total_cmp(&far(b)));
    spots.into_iter().find(|&(x, y)| taken.iter().all(|t| x >= t[2] + gap - 1e-9 || x + w <= t[0] - gap + 1e-9 || y >= t[3] + gap - 1e-9 || y + d <= t[1] - gap + 1e-9))
}

/// In `Item::looks`: the color is printed with the item's own filament.
pub const PART_FILAMENT: usize = usize::MAX;

/// Most filaments a plate may have (four AMS units of four).
pub const MAX_FILAMENTS: usize = 16;

/// Colors given to filaments whose preset has none, as Orca does.
pub const PALETTE: [&str; 8] = ["#F2F2F2", "#2E2E2E", "#E83A3A", "#2F7BE8", "#F5C518", "#2EAD5B", "#F08A24", "#9B5DE5"];

/// "#RRGGBB" (or "RRGGBB") as sRGB 0..1.
pub fn rgb_of(hex: &str) -> Option<[f32; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() < 6 || !h.is_char_boundary(6) {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
    Some([b(0)?, b(2)?, b(4)?])
}

/// sRGB 0..1 as "#RRGGBB".
pub fn hex_of(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]))
}

/// What an item is made of.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    /// The whole part: its bodies together, where they are in the model.
    Part,
    /// A body of the part, by its number.
    Body(usize),
    /// A component of the assembly: all of its bodies.
    Component(u32),
    /// Several bodies or components printed as one object, where they are
    /// in the model to each other (a hinge printed in place).
    Group(Vec<Source>),
}

impl Plate {
    /// How many beds there are.
    pub fn bed_count(&self) -> usize {
        self.beds.max(1)
    }

    pub fn new_id(&mut self) -> u32 {
        self.next_id = self.next_id.max(self.items.iter().map(|i| i.id).max().unwrap_or(0)) + 1;
        self.next_id
    }

    pub fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn item_mut(&mut self, id: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// The presets of all filaments, the first one's first.
    pub fn filaments(&self) -> Vec<String> {
        std::iter::once(self.filament.clone()).chain(self.more_filaments.iter().cloned()).collect()
    }

    /// The AMS slot of a filament, when it is known.
    pub fn ams_slot(&self, i: usize) -> Option<i32> {
        self.ams.get(i).copied().filter(|s| *s >= 0)
    }

    /// The filaments loaded in the printer: (preset, "#RRGGBB", slot) for
    /// each. Parts on a filament no longer there go to the first.
    pub fn set_loaded(&mut self, loaded: &[(String, String, i32)]) -> bool {
        let Some(first) = loaded.first() else { return false };
        let loaded = &loaded[..loaded.len().min(MAX_FILAMENTS)];
        self.filament = first.0.clone();
        self.more_filaments = loaded[1..].iter().map(|l| l.0.clone()).collect();
        self.colours = loaded.iter().map(|l| l.1.clone()).collect();
        self.ams = loaded.iter().map(|l| l.2).collect();
        for i in &mut self.items {
            if i.filament >= loaded.len() {
                i.filament = 0;
            }
            i.looks.retain(|_, f| *f < loaded.len() || *f == PART_FILAMENT);
        }
        self.looks.retain(|_, f| *f < loaded.len());
        true
    }

    /// Adds a filament (the preset of the last one, the next color).
    pub fn add_filament(&mut self) -> bool {
        let all = self.filaments();
        if all.len() >= MAX_FILAMENTS {
            return false;
        }
        self.more_filaments.push(all.last().cloned().unwrap_or_default());
        let n = all.len();
        if !self.ams.is_empty() {
            self.ams.resize(n, -1);
            self.ams.push(-1);
        }
        if self.colours.len() > n {
            self.colours.truncate(n);
        }
        self.colours.resize(n, String::new());
        self.colours.push(PALETTE[n % PALETTE.len()].into());
        true
    }

    /// Takes a filament away (not the first): what was printed with it gets
    /// the first, and those after it move up one.
    pub fn remove_filament(&mut self, n: usize) -> bool {
        if n == 0 || n > self.more_filaments.len() {
            return false;
        }
        self.more_filaments.remove(n - 1);
        if n < self.colours.len() {
            self.colours.remove(n);
        }
        if n < self.ams.len() {
            self.ams.remove(n);
        }
        // Colors of the filament taken away are printed with the part's.
        let less = |looks: &mut BTreeMap<String, usize>| *looks = std::mem::take(looks).into_iter().filter(|(_, f)| *f != n).map(|(c, f)| (c, if f > n && f != PART_FILAMENT { f - 1 } else { f })).collect();
        for i in &mut self.items {
            if i.filament == n {
                i.filament = 0;
            } else if i.filament > n {
                i.filament -= 1;
            }
            less(&mut i.looks);
        }
        less(&mut self.looks);
        true
    }
}

/// A point of the model's space on the bed (x, y, z up).
pub fn to_bed(p: DVec3) -> DVec3 {
    DVec3::new(p.x, -p.z, p.y)
}

/// A point of the bed in the model's space.
pub fn from_bed(p: DVec3) -> DVec3 {
    DVec3::new(p.x, p.z, -p.y)
}

/// Where a model point of an item is on the plate (in the model's space).
pub fn placed(item: &Item, p: DVec3) -> DVec3 {
    item.pose.point(p * item.scale)
}

/// A mesh: points and triangles.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub points: Vec<DVec3>,
    pub triangles: Vec<[usize; 3]>,
    /// The color of the appearance each triangle has in the model (sRGB),
    /// None where it has none (empty: none at all).
    pub looks: Vec<Option<[u8; 3]>>,
    /// The edges of the model's faces (where two faces meet), as points.
    pub edges: Vec<[usize; 2]>,
    /// Inside a curved face, where two triangles meet: [point, point,
    /// triangle, triangle]. The outline of a round face is where one of
    /// them faces the eye and the other does not.
    pub folds: Vec<[usize; 4]>,
}

impl Mesh {
    /// Lowest and highest corner.
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let first = *self.points.first()?;
        Some(self.points.iter().fold((first, first), |(a, b), p| (a.min(*p), b.max(*p))))
    }

    /// Another mesh added to it, where that one is.
    pub fn append(&mut self, other: &Mesh) {
        let (base, tri0) = (self.points.len(), self.triangles.len());
        self.points.extend(other.points.iter().copied());
        self.triangles.extend(other.triangles.iter().map(|t| t.map(|k| k + base)));
        self.edges.extend(other.edges.iter().map(|e| e.map(|k| k + base)));
        self.folds.extend(other.folds.iter().map(|&[p, q, s, t]| [p + base, q + base, s + tri0, t + tri0]));
        if !other.looks.is_empty() || !self.looks.is_empty() {
            self.looks.resize(tri0, None);
            self.looks.extend(other.looks.iter().copied());
            self.looks.resize(self.triangles.len(), None);
        }
    }

    /// Its points moved as the item is.
    pub fn placed(&self, item: &Item) -> Mesh {
        Mesh { points: self.points.iter().map(|p| placed(item, *p)).collect(), triangles: self.triangles.clone(), looks: self.looks.clone(), edges: self.edges.clone(), folds: self.folds.clone() }
    }

    /// The colors of appearances on it, each once.
    pub fn look_colors(&self) -> Vec<[u8; 3]> {
        // Few colors, many triangles (asked for each frame): no sort of all.
        let mut v: Vec<[u8; 3]> = vec![];
        let mut last = None;
        for c in self.looks.iter().flatten() {
            if last != Some(*c) {
                last = Some(*c);
                if !v.contains(c) {
                    v.push(*c);
                }
            }
        }
        v.sort();
        v
    }

    /// The filament of each triangle (0 the first): that of its appearance's
    /// color (`of`), else the item's.
    pub fn filaments(&self, item: &Item, of: &dyn Fn([u8; 3]) -> Option<usize>) -> Vec<usize> {
        (0..self.triangles.len()).map(|t| self.looks.get(t).copied().flatten().and_then(of).unwrap_or(item.filament)).collect()
    }

    /// A 3MF of the item in the bed's axes, each triangle painted with its
    /// filament (`filaments`, as `filaments` gives them), as OrcaSlicer reads
    /// a part of several colors.
    pub fn three_mf_on_bed(&self, item: &Item, filaments: &[usize]) -> Vec<u8> {
        let body = crate::export::MeshBody { name: item.name.clone(), points: self.points.iter().map(|p| to_bed(*p)).collect(), triangles: self.triangles.clone() };
        let paint: Vec<u8> = filaments.iter().map(|f| (f + 1).min(255) as u8).collect();
        crate::export::three_mf_painted(&[body], &[paint])
    }

    /// Binary STL, in the bed's axes.
    pub fn stl_on_bed(&self) -> Vec<u8> {
        let mut b = vec![0u8; 80];
        b.extend((self.triangles.len() as u32).to_le_bytes());
        for t in &self.triangles {
            let p = t.map(|i| to_bed(self.points[i]));
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            for v in std::iter::once(n).chain(p) {
                for c in v.to_array() {
                    b.extend((c as f32).to_le_bytes());
                }
            }
            b.extend([0, 0]);
        }
        b
    }
}

/// The turn that lays a face, whose outward normal (in the model's space,
/// as the item is now) is `n`, flat on the bed.
pub fn lay_flat(n: DVec3) -> DQuat {
    DQuat::from_rotation_arc(n.normalize_or(DVec3::NEG_Y), DVec3::NEG_Y)
}

/// The item turned by `q` about its middle, and set down on the bed where
/// its middle was. `mesh` is the item's own (unplaced) mesh.
pub fn turn(item: &mut Item, mesh: &Mesh, q: DQuat) {
    let Some((a, b)) = mesh.placed(item).bounds() else { return };
    let mid = (a + b) / 2.0;
    item.pose = Pose { t: q * (item.pose.t - mid) + mid, q: (q * item.pose.q).normalize() };
    drop_to_bed(item, mesh);
}

/// Moved up or down so that it stands on the bed.
pub fn drop_to_bed(item: &mut Item, mesh: &Mesh) {
    if let Some((a, _)) = mesh.placed(item).bounds() {
        item.pose.t.y -= a.y;
    }
}

/// The flat side it stands best on: of the faces of its convex outline,
/// the one with the most area below which nothing is, as the outward
/// normal (in the model's space, as the item is now).
pub fn best_face_down(item: &Item, mesh: &Mesh) -> Option<DVec3> {
    let m = mesh.placed(item);
    let (lo, hi) = m.bounds()?;
    let size = (hi - lo).length().max(1e-9);
    // Facets grouped by their direction.
    let mut groups: Vec<(DVec3, f64, f64)> = vec![];
    for t in &m.triangles {
        let p = t.map(|i| m.points[i]);
        let c = (p[1] - p[0]).cross(p[2] - p[0]);
        let area = c.length() / 2.0;
        if area < 1e-12 {
            continue;
        }
        let n = c.normalize();
        let d = n.dot(p[0]);
        match groups.iter_mut().find(|g| g.0.dot(n) > 0.9998 && (g.2 - d).abs() < 1e-3 * size) {
            Some(g) => g.1 += area,
            None => groups.push((n, area, d)),
        }
    }
    // A face it can stand on has every point behind it.
    let support = |n: DVec3, d: f64| m.points.iter().all(|p| n.dot(*p) <= d + 1e-4 * size);
    groups.sort_by(|a, b| b.1.total_cmp(&a.1));
    groups.into_iter().find(|g| support(g.0, g.2)).map(|g| g.0)
}

/// A flat side a part can stand on, as Lay on Face shows it.
#[derive(Clone, Debug)]
pub struct StandFace {
    /// Outward normal, in the bed's space as the item is now.
    pub normal: DVec3,
    pub area: f64,
    /// Its triangles, in the bed's space.
    pub triangles: Vec<[DVec3; 3]>,
}

/// The flat sides a part can stand on: planes of its facets that have the
/// whole part behind them, the largest first (at most `most`).
pub fn standing_faces(item: &Item, mesh: &Mesh, most: usize) -> Vec<StandFace> {
    let m = mesh.placed(item);
    let Some((lo, hi)) = m.bounds() else { return vec![] };
    let size = (hi - lo).length().max(1e-9);
    // Facets of one plane: CAD planes give the same normal to all of
    // their triangles, so rounded numbers find them.
    let mut groups: std::collections::HashMap<[i64; 4], StandFace> = std::collections::HashMap::new();
    for t in &m.triangles {
        let p = t.map(|i| m.points[i]);
        let c = (p[1] - p[0]).cross(p[2] - p[0]);
        let area = c.length() / 2.0;
        if area < 1e-12 {
            continue;
        }
        let n = c.normalize();
        let d = n.dot(p[0]);
        let key = [(n.x * 2e3).round() as i64, (n.y * 2e3).round() as i64, (n.z * 2e3).round() as i64, (d / (1e-3 * size)).round() as i64];
        let g = groups.entry(key).or_insert_with(|| StandFace { normal: n, area: 0.0, triangles: vec![] });
        g.area += area;
        g.triangles.push(p);
    }
    let mut groups: Vec<StandFace> = groups.into_values().collect();
    groups.sort_by(|a, b| b.area.total_cmp(&a.area));
    // A side it can stand on has every point behind it. The largest
    // planes are asked, enough to find the ones that matter.
    let stands = |g: &StandFace| {
        let d = g.normal.dot(g.triangles[0][0]);
        m.points.iter().all(|p| g.normal.dot(*p) <= d + 1e-4 * size)
    };
    let found: Vec<StandFace> = groups.into_iter().take(400).filter(stands).collect();
    let Some(largest) = found.first().map(|f| f.area) else { return vec![] };
    // Thin strips of a curved side are not sides to stand on.
    found.into_iter().filter(|f| f.area >= largest * 0.01).take(most).collect()
}

/// Items placed side by side on a bed of this size (mm), from its front left
/// corner, each with its outline (lowest and highest model corner).
pub fn arrange(items: &mut [(&mut Item, (DVec3, DVec3))], bed: (f64, f64), gap: f64) {
    // Largest first, in rows from the front.
    items.sort_by(|a, b| {
        let s = |x: &(DVec3, DVec3)| (x.1.x - x.0.x) * (x.1.z - x.0.z);
        s(&b.1).total_cmp(&s(&a.1))
    });
    let (mut x, mut y, mut row) = (gap, gap, 0.0f64);
    for (item, (lo, hi)) in items.iter_mut() {
        let (w, d) = (hi.x - lo.x, hi.z - lo.z);
        if x + w > bed.0 - gap && x > gap {
            x = gap;
            y += row + gap;
            row = 0.0;
        }
        // On the bed: (x, y) is its front left corner.
        let want = DVec3::new(x, 0.0, -y);
        let now = DVec3::new(lo.x, lo.y, hi.z);
        item.pose.t += want - now;
        x += w + gap;
        row = row.max(d);
    }
}

/// How long a print takes and what it uses (OrcaSlicer's statistics).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub seconds: f64,
    pub grams: f64,
    /// Filament, mm.
    pub length: f64,
    pub cost: f64,
    pub layers: usize,
    /// Time and grams of each kind of line ("Outer wall"...).
    pub features: Vec<(String, f64, f64)>,
    /// Grams and mm of each filament, the first one's first.
    pub filaments: Vec<(f64, f64)>,
    /// Times the filament is changed.
    pub changes: usize,
}

impl Stats {
    /// From `plate_N.statistics.json`.
    pub fn read(text: &str) -> Option<Stats> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let s = &v["summary"];
        let f = |x: &serde_json::Value| x.as_f64().unwrap_or(0.0);
        let mut features: Vec<(String, f64, f64)> = s["features"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), f(&x["time"]), f(&x["weight"]))).collect()).unwrap_or_default();
        features.sort_by(|a, b| b.1.total_cmp(&a.1));
        let length: f64 = s["filaments"].as_array().map(|a| a.iter().map(|x| f(&x["length"])).sum()).unwrap_or(0.0);
        // By their number (from 1); one not used may be missing.
        let mut filaments: Vec<(f64, f64)> = vec![];
        for (k, x) in s["filaments"].as_array().into_iter().flatten().enumerate() {
            let id = x["id"].as_u64().map_or(k, |i| (i as usize).saturating_sub(1)).min(MAX_FILAMENTS * 4);
            if filaments.len() <= id {
                filaments.resize(id + 1, (0.0, 0.0));
            }
            filaments[id] = (f(&x["weight"]), f(&x["length"]));
        }
        let changes = s["filament_changes"].as_u64().unwrap_or(0) as usize;
        Some(Stats { seconds: f(&s["time"]), grams: f(&s["weight"]), length, cost: f(&s["filament_cost"]), layers: s["layer_count"].as_u64().unwrap_or(0) as usize, features, filaments, changes })
    }

    /// "1 h 42 min", "12 min", "45 s".
    pub fn time_text(&self) -> String {
        let s = self.seconds.round() as u64;
        match (s / 3600, (s % 3600) / 60) {
            (0, 0) => format!("{s} s"),
            (0, m) => format!("{m} min"),
            (h, m) => format!("{h} h {m} min"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(size: f64) -> Mesh {
        let p = |x: f64, y: f64, z: f64| DVec3::new(x, y, z) * size;
        let points = vec![p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.), p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)];
        let triangles = vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [2, 3, 7], [2, 7, 6], [1, 2, 6], [1, 6, 5], [0, 4, 7], [0, 7, 3]];
        Mesh { points, triangles, looks: vec![], edges: vec![], folds: vec![] }
    }

    fn item() -> Item {
        Item { id: 1, name: "Cube".into(), source: Source::Body(0), pose: Pose::default(), scale: 1.0, filament: 0, looks: Default::default() }
    }

    #[test]
    fn the_bed_is_under_the_model() {
        // Up in the model is up on the printer; the front is the front.
        assert_eq!(to_bed(DVec3::Y), DVec3::Z);
        assert_eq!(to_bed(DVec3::Z), DVec3::NEG_Y);
        let p = DVec3::new(1.0, 2.0, 3.0);
        assert_eq!(from_bed(to_bed(p)), p);
    }

    #[test]
    fn a_turned_item_stands_on_the_bed() {
        let mesh = cube(10.0);
        let mut it = item();
        it.pose.t = DVec3::new(50.0, 7.0, -50.0);
        turn(&mut it, &mesh, DQuat::from_rotation_x(0.5));
        let (lo, hi) = mesh.placed(&it).bounds().unwrap();
        assert!(lo.y.abs() < 1e-9, "{lo}");
        // About its middle: still where it was.
        assert!(((lo.x + hi.x) / 2.0 - 55.0).abs() < 1e-9);
        // Laid on its +X side.
        let mut it = item();
        turn(&mut it, &mesh, lay_flat(DVec3::X));
        let (lo, hi) = mesh.placed(&it).bounds().unwrap();
        assert!(lo.y.abs() < 1e-9 && (hi.y - 10.0).abs() < 1e-9);
    }

    #[test]
    fn it_stands_on_its_largest_flat_side() {
        // A flat plate standing on its edge lies down.
        let mut m = cube(1.0);
        m.points.iter_mut().for_each(|p| *p *= DVec3::new(40.0, 30.0, 4.0));
        let it = item();
        let n = best_face_down(&it, &m).unwrap();
        assert!(n.z.abs() > 0.999, "{n}");
    }

    #[test]
    fn appearance_colors_go_to_the_slicer_as_paint_colors() {
        assert_eq!([0, 1, 2, 3, 4, 18].map(crate::export::paint_code), ["", "4", "8", "0C", "1C", "FC"]);
        let mut it = item();
        it.filament = 1;
        let mut m = cube(10.0);
        // The top red, one side blue; red is printed with the third filament.
        m.looks = vec![None, None, Some([255, 0, 0]), Some([255, 0, 0]), Some([0, 0, 255]), Some([0, 0, 255]), None, None, None, None, None, None];
        assert_eq!(m.look_colors(), [[0, 0, 255], [255, 0, 0]]);
        let of = |c: [u8; 3]| (c == [255, 0, 0]).then_some(2);
        let f = m.filaments(&it, &of);
        assert_eq!(f, [1, 1, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1]);
        let zip = m.three_mf_on_bed(&it, &f);
        let text = crate::import::zip::files(&zip, ".model").unwrap().into_iter().flat_map(|f| f.1).collect::<Vec<u8>>();
        let text = String::from_utf8_lossy(&text);
        assert_eq!(text.matches("paint_color=\"0C\"").count(), 2, "{text}");
        assert_eq!(text.matches("paint_color=\"8\"").count(), 10);
        // Taking filament 3 away: its color goes back to the part's.
        it.looks = [("#0000FF".to_string(), 2), ("#00FF00".to_string(), 1), ("#FFFFFF".to_string(), PART_FILAMENT)].into();
        let mut plate = Plate { items: vec![it], more_filaments: vec!["A".into(), "B".into()], looks: [("#FF0000".to_string(), 2)].into(), ..Default::default() };
        assert!(plate.remove_filament(2));
        assert!(plate.looks.is_empty());
        assert_eq!(plate.items[0].looks, [("#00FF00".to_string(), 1), ("#FFFFFF".to_string(), PART_FILAMENT)].into());
    }

    #[test]
    fn the_sides_a_part_can_stand_on_are_found() {
        // A cube: six sides, two triangles each.
        let faces = standing_faces(&item(), &cube(10.0), 40);
        assert_eq!(faces.len(), 6);
        assert!(faces.iter().all(|f| (f.area - 100.0).abs() < 1e-9 && f.triangles.len() == 2));
        // An L made of two boxes: its outer sides are sides to stand on.
        let mut l = cube(1.0);
        l.points.iter_mut().for_each(|p| *p *= DVec3::new(30.0, 5.0, 10.0));
        let mut up = cube(1.0);
        up.points.iter_mut().for_each(|p| *p = *p * DVec3::new(5.0, 20.0, 10.0));
        let k = l.points.len();
        l.points.extend(up.points);
        l.triangles.extend(up.triangles.iter().map(|t| t.map(|i| i + k)));
        let faces = standing_faces(&item(), &l, 40);
        let has = |n: DVec3| faces.iter().any(|f| f.normal.dot(n) > 0.999);
        assert!(has(DVec3::NEG_Y) && has(DVec3::NEG_X) && has(DVec3::X) && has(DVec3::Z) && has(DVec3::NEG_Z));
        // The top of the long arm has the upright above it: not a side.
        assert!(!faces.iter().any(|f| f.normal.dot(DVec3::Y) > 0.999 && f.triangles[0][0].y < 6.0));
    }

    #[test]
    fn items_are_arranged_apart_on_the_bed() {
        let mesh = cube(30.0);
        let mut a = item();
        let mut b = Item { id: 2, ..item() };
        let bounds = mesh.bounds().unwrap();
        let mut list = vec![(&mut a, bounds), (&mut b, bounds)];
        arrange(&mut list, (220.0, 220.0), 5.0);
        let (la, ha) = mesh.placed(&a).bounds().unwrap();
        let (lb, _) = mesh.placed(&b).bounds().unwrap();
        // Side by side, on the bed (x from 0, y from 0 toward the back).
        assert!(la.x >= 0.0 && lb.x >= ha.x + 4.9, "{la} {ha} {lb}");
        assert!(to_bed(la).y >= -1e-9 && to_bed(DVec3::new(0.0, 0.0, la.z)).y <= 220.0);
    }

    #[test]
    fn an_stl_on_the_bed_has_z_up() {
        let mut it = item();
        it.pose.t = DVec3::new(10.0, 0.0, -20.0);
        let bytes = cube(10.0).placed(&it).stl_on_bed();
        assert_eq!(bytes.len(), 84 + 12 * 50);
        let f = |o: usize| f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
        // Every corner of the first triangle: x 10..20, y (back) 20..30, z 0..10.
        for k in 0..3 {
            let (x, y, z) = (f(84 + 12 + k * 12), f(84 + 16 + k * 12), f(84 + 20 + k * 12));
            assert!((10.0..=20.0).contains(&x) && (10.0..=30.0).contains(&y) && (0.0..=10.0).contains(&z), "{x} {y} {z}");
        }
    }

    #[test]
    fn a_free_spot_is_found_beside_what_is_there() {
        let bed = (220.0, 200.0);
        // Nothing there: in the middle.
        assert_eq!(free_spot(&[], (20.0, 10.0), bed, 5.0), Some((100.0, 95.0)));
        // Too large for the bed.
        assert_eq!(free_spot(&[], (230.0, 10.0), bed, 5.0), None);
        // One in the middle: beside it, apart by the gap at least.
        let taken = [[90.0, 90.0, 130.0, 110.0]];
        let (x, y) = free_spot(&taken, (20.0, 10.0), bed, 5.0).unwrap();
        let apart = x >= 135.0 - 1e-9 || x + 20.0 <= 85.0 + 1e-9 || y >= 115.0 - 1e-9 || y + 10.0 <= 85.0 + 1e-9;
        assert!(apart, "{x} {y}");
        assert!(x >= 5.0 - 1e-9 && x + 20.0 <= 215.0 + 1e-9 && y >= 5.0 - 1e-9 && y + 10.0 <= 195.0 + 1e-9);
        // The bed full: none.
        assert_eq!(free_spot(&[[0.0, 0.0, 220.0, 200.0]], (20.0, 10.0), bed, 5.0), None);
        assert_eq!(bed_pitch(250.0), 300.0);
    }

    #[test]
    fn statistics_are_read() {
        let s = Stats::read(r#"{"summary":{"time":6125.4,"weight":23.4,"filament_cost":0.5,"layer_count":214,"filaments":[{"length":7800.0}],"features":{"Outer wall":{"time":300,"weight":2.0},"Sparse infill":{"time":900,"weight":8.0}}}}"#).unwrap();
        assert_eq!((s.layers, s.length), (214, 7800.0));
        assert_eq!(s.features[0].0, "Sparse infill");
        assert_eq!(s.time_text(), "1 h 42 min");
    }

    #[test]
    fn filaments_are_counted_by_their_number() {
        let s = Stats::read(r#"{"summary":{"time":60,"weight":7.3,"filament_changes":100,"filaments":[{"id":1,"length":1219.4,"weight":3.65},{"id":3,"length":1212.2,"weight":3.63}]}}"#).unwrap();
        assert_eq!(s.changes, 100);
        assert_eq!(s.filaments, vec![(3.65, 1219.4), (0.0, 0.0), (3.63, 1212.2)]);
    }

    #[test]
    fn filaments_are_added_and_taken_away() {
        let mut p = Plate { filament: "Generic PLA".into(), items: vec![item()], ..Default::default() };
        assert!(p.add_filament());
        assert!(p.add_filament());
        assert_eq!(p.filaments(), vec!["Generic PLA"; 3]);
        assert_eq!(p.colours, vec!["", PALETTE[1], PALETTE[2]]);
        p.colours[1] = "#000000".into();
        p.items[0].filament = 2;
        assert!(p.remove_filament(1));
        assert_eq!((p.filaments().len(), p.items[0].filament), (2, 1));
        assert_eq!(p.colours, vec!["", PALETTE[2]]);
        assert!(p.remove_filament(1));
        assert_eq!(p.items[0].filament, 0);
        assert!(!p.remove_filament(1));
        assert!(!p.remove_filament(0));
        for _ in 0..40 {
            p.add_filament();
        }
        assert_eq!(p.filaments().len(), MAX_FILAMENTS);
        assert_eq!(rgb_of("#FF8000"), Some([1.0, 128.0 / 255.0, 0.0]));
        assert_eq!(hex_of([1.0, 0.5, 0.0]), "#FF8000");
        assert_eq!(rgb_of("#FFF"), None);
    }
}
