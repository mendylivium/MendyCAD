#pragma once
// Mendy CAD additions to cadrum; see surface.cpp.

#include "cadrum/src/ffi.h"
#include <memory>
#include <vector>

namespace cadrum {

// One open surface per wire.
std::unique_ptr<std::vector<TopoDS_Solid>> make_surface_prism(const std::vector<TopoDS_Wire>& wires, double dx, double dy, double dz);
// What is left of `shape` without `faces`, one body per connected piece.
std::unique_ptr<std::vector<TopoDS_Solid>> remove_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces);
// Remove `faces` and extend their neighbours to close the gap.
std::unique_ptr<std::vector<TopoDS_Solid>> heal_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces);
bool edge_is_seam(const TopoDS_Edge& edge, const TopoDS_Face& face);
bool solid_is_closed(const TopoDS_Solid& shape);
// Exact mass properties, also with splines; see surface.cpp.
void solid_mass(const TopoDS_Solid& shape, rust::Slice<double> out);
// Solid between two coaxial cylinders, bounded by a loop of (angle, height) points.
std::unique_ptr<TopoDS_Solid> make_wrapped(double ox, double oy, double oz, double zx, double zy, double zz, double xx, double xy, double xz, double r1, double r2, rust::Slice<const double> data);

} // namespace cadrum
