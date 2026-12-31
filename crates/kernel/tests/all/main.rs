//! All the tests of the kernel, in one program: each file was a program of
//! its own, and linking OCCT 25 times took most of the time of a test run.

mod advanced;
mod assembly;
mod complete;
mod copy_slot_spline;
mod drawing;
mod equations_text;
#[cfg(not(feature = "own"))]
mod faults;
mod features;
mod features_with_text;
mod deform;
mod flex;
mod hardware;
mod high_value;
mod import;
mod joined;
mod limits;
mod loft_splines;
mod mesh_fit;
mod more_surfaces;
mod move_face;
mod plastic;
mod profile_files;
mod reference;
mod sheet;
mod speed;
mod split;
mod surface_features;
mod surfaces;
mod through_all;
mod weld;
mod wrap_text;
