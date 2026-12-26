//! Simulation of solids by finite elements: a solid is divided into
//! tetrahedra ([`mesh`]), and what holds it and pushes on it gives how it
//! bends and what it bears. Millimetres, newtons, megapascals, tonnes.

mod same;
pub mod better;
pub mod contact;
pub mod delaunay;
pub mod element;
pub mod fall;
pub mod flow;
pub mod heat;
pub mod lighten;
pub mod mesh;
pub mod model;
pub mod modes;
pub mod skin;
pub mod sparse;

pub use glam::DVec3;
pub use contact::{Bolt, Touch};
pub use mesh::{Fineness, Mesh, divide};
pub use model::{Answer, Frame, Hold, Load, Material, Model, mises, principal, steady};
pub use flow::{Blown, Flow, flow};
pub use fall::{Fall, Fallen, fall, speed_after, steps_for};
pub use lighten::{Lighten, Lighter, lighten};
pub use heat::{Heat, Warmth, warmth};
pub use modes::{Mode, buckling, frequencies};
pub use skin::Shape;
