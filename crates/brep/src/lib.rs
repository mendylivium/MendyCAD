//! Mendy CAD's own solid modelling kernel. Solids are their exact faces,
//! edges and vertices; operations take them and give new ones, or say why
//! they could not.

pub mod bent;
pub mod blend;
pub mod boolean;
pub mod cdt;
pub mod clean;
pub mod curve;
pub mod given;
pub mod hollow;
pub mod io;
pub mod isect;
pub mod make;
pub mod many;
pub mod mass;
pub mod math;
pub mod mend;
pub mod mesh;
pub mod moved;
pub mod nurbs;
pub mod plain;
pub mod sheets;
pub mod skin;
pub mod step;
pub mod surf;
pub mod sweep;
pub mod tight;
pub mod topo;
pub mod trim;

/// Maps and sets that go over their entries in the same order every run:
/// where a result depends on that order, it does not change from run to run.
pub mod hash {
    pub type Fixed = std::hash::BuildHasherDefault<std::collections::hash_map::DefaultHasher>;
    pub type HashMap<K, V> = std::collections::HashMap<K, V, Fixed>;
    pub type HashSet<K> = std::collections::HashSet<K, Fixed>;
}
mod api;
mod dress;

pub use api::*;
pub use glam::{self, DMat3, DMat4, DQuat, DVec2, DVec3};
