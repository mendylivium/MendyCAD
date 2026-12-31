//! The tests of mendy-kernel, run on our own modelling kernel.

extern crate mendy_kernel_brep as mendy_kernel;

#[path = "../../../kernel/tests/all/advanced.rs"]
mod advanced;
#[path = "../../../kernel/tests/all/assembly.rs"]
mod assembly;
#[path = "../../../kernel/tests/all/complete.rs"]
mod complete;
#[path = "../../../kernel/tests/all/copy_slot_spline.rs"]
mod copy_slot_spline;
#[path = "../../../kernel/tests/all/drawing.rs"]
mod drawing;
#[path = "../../../kernel/tests/all/equations_text.rs"]
mod equations_text;
#[path = "../../../kernel/tests/all/features.rs"]
mod features;
#[path = "../../../kernel/tests/all/features_with_text.rs"]
mod features_with_text;
#[path = "../../../kernel/tests/all/deform.rs"]
mod deform;
#[path = "../../../kernel/tests/all/flex.rs"]
mod flex;
#[path = "../../../kernel/tests/all/hardware.rs"]
mod hardware;
#[path = "../../../kernel/tests/all/high_value.rs"]
mod high_value;
#[path = "../../../kernel/tests/all/import.rs"]
mod import;
#[path = "../../../kernel/tests/all/joined.rs"]
mod joined;
#[path = "../../../kernel/tests/all/limits.rs"]
mod limits;
#[path = "../../../kernel/tests/all/loft_splines.rs"]
mod loft_splines;
#[path = "../../../kernel/tests/all/mesh_fit.rs"]
mod mesh_fit;
#[path = "../../../kernel/tests/all/more_surfaces.rs"]
mod more_surfaces;
#[path = "../../../kernel/tests/all/move_face.rs"]
mod move_face;
#[path = "../../../kernel/tests/all/plastic.rs"]
mod plastic;
#[path = "../../../kernel/tests/all/profile_files.rs"]
mod profile_files;
#[path = "../../../kernel/tests/all/reference.rs"]
mod reference;
#[path = "../../../kernel/tests/all/sheet.rs"]
mod sheet;
#[path = "../../../kernel/tests/all/speed.rs"]
mod speed;
#[path = "../../../kernel/tests/all/split.rs"]
mod split;
#[path = "../../../kernel/tests/all/surface_features.rs"]
mod surface_features;
#[path = "../../../kernel/tests/all/surfaces.rs"]
mod surfaces;
#[path = "../../../kernel/tests/all/through_all.rs"]
mod through_all;
#[path = "../../../kernel/tests/all/weld.rs"]
mod weld;
#[path = "../../../kernel/tests/all/wrap_text.rs"]
mod wrap_text;
