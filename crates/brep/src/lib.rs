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
pub mod sheets;
pub mod skin;
pub mod step;
pub mod surf;
pub mod sweep;
pub mod topo;
pub mod trim;

mod api;
mod dress;

pub use api::*;
pub use glam::{self, DMat3, DMat4, DQuat, DVec2, DVec3};
