#pragma once
// Mendy CAD additions to cadrum; see surface.cpp.

#include "cadrum/src/ffi.h"
#include <memory>
#include <vector>

namespace cadrum {

// See ffi.cpp.
bool mesh_all(const TopoDS_Shape& shape, double linear, double angular, bool relative, bool parallel);
// One open surface per wire.
std::unique_ptr<std::vector<TopoDS_Solid>> make_surface_prism(const std::vector<TopoDS_Wire>& wires, double dx, double dy, double dz);
// What is left of `shape` without `faces`, one body per connected piece.
std::unique_ptr<std::vector<TopoDS_Solid>> remove_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces);
// Remove `faces` and extend their neighbours to close the gap.
std::unique_ptr<std::vector<TopoDS_Solid>> heal_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces);
bool edge_is_seam(const TopoDS_Edge& edge, const TopoDS_Face& face);
bool solid_is_closed(const TopoDS_Solid& shape);
// The same geometry once more, without copying it.
std::unique_ptr<TopoDS_Solid> solid_share(const TopoDS_Solid& shape);
// Is it the same geometry, in the same place?
bool solid_same(const TopoDS_Solid& a, const TopoDS_Solid& b);
// Exact mass properties, also with splines; see surface.cpp.
void solid_mass(const TopoDS_Solid& shape, rust::Slice<double> out);
// Volume and center of mass, the faces being worked out side by side.
void solid_quick(const TopoDS_Solid& shape, rust::Slice<double> out);
// Area and center of each face.
void faces_quick(const std::vector<TopoDS_Face>& faces, rust::Slice<double> out);
// Solid between two coaxial cylinders, bounded by a loop of (angle, height) points.
std::unique_ptr<TopoDS_Solid> make_wrapped_cone(double ox, double oy, double oz, double zx, double zy, double zz, double xx, double xy, double xz, double radius, double semi, double t1, double t2, rust::Slice<const double> data);
// A fillet of an open surface.
std::unique_ptr<TopoDS_Solid> surface_fillet(const TopoDS_Solid& shape, const std::vector<TopoDS_Edge>& edges, double radius, bool chamfer);
// A solid between an open surface and the one at a distance from it.
std::unique_ptr<std::vector<TopoDS_Solid>> thicken(const TopoDS_Solid& shape, double thickness);
std::unique_ptr<TopoDS_Solid> make_wrapped(double ox, double oy, double oz, double zx, double zy, double zz, double xx, double xy, double xz, double r1, double r2, rust::Slice<const double> data);

// A body of triangles that share their points; flat parts become one face.
std::unique_ptr<std::vector<TopoDS_Solid>> make_mesh_body(rust::Slice<const double> points, rust::Slice<const uint32_t> triangles);
std::unique_ptr<std::vector<TopoDS_Solid>> make_brep_body(rust::Slice<const double> vertices, rust::Slice<const double> edge_data, rust::Slice<const uint32_t> edge_at, rust::Slice<const double> face_data, rust::Slice<const uint32_t> face_at, double tolerance);

} // namespace cadrum
