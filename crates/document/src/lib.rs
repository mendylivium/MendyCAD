//! Mendy CAD document model — pure data and math, no rendering, no kernel.

pub mod art;
pub mod assembly;
pub mod config;
pub mod define;
pub mod document;
pub mod drawing;
pub mod dynamics;
pub mod equation;
pub mod export;
pub mod extra;
pub mod files;
pub mod gltf;
pub mod hardware;
pub mod import;
pub mod looks;
pub mod motion;
pub mod plan;
pub mod planes;
pub mod plot;
pub mod plugin;
pub mod profile;
pub mod repair;
pub mod shapes;
pub mod silhouette;
pub mod cam;
pub mod simulation;
pub mod sketch;
pub mod sketch3d;
pub mod sketch_ops;
pub mod solver;
pub mod spline;
pub mod text;
pub mod units;
pub mod weld;

pub use document::*;
pub use glam::{DMat3, DQuat, DVec2, DVec3};
