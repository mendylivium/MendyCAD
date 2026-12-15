#pragma once
// Mendy CAD additions to cadrum: making and changing surfaces, and flex; see more.cpp.

#include "cadrum/src/ffi.h"
#include <memory>
#include <vector>

namespace cadrum {

std::unique_ptr<std::vector<TopoDS_Wire>> wire_vec_new();
void wire_vec_push(std::vector<TopoDS_Wire>& v, const TopoDS_Wire& w);

using Bodies = std::unique_ptr<std::vector<TopoDS_Solid>>;

Bodies surf_revolve(const std::vector<TopoDS_Wire>& wires, rust::Slice<const double> axis, double angle);
Bodies surf_sweep(const std::vector<TopoDS_Wire>& profile, const std::vector<TopoDS_Wire>& spine, double ux, double uy, double uz);
Bodies surf_loft(const std::vector<TopoDS_Wire>& wires, bool ruled);
Bodies surf_network(const std::vector<TopoDS_Wire>& one, const std::vector<TopoDS_Wire>& two);
Bodies surf_planar(const std::vector<TopoDS_Edge>& edges);
// `edges` are the rim. With `tangent`, it runs on smoothly from the faces of `around` there.
Bodies surf_fill(const std::vector<TopoDS_Edge>& edges, const std::vector<TopoDS_Solid>& around, bool tangent, double height);
Bodies surf_offset(const std::vector<TopoDS_Face>& faces, double by);
// 0: square to the faces, 1: going on from them, 2: along a direction.
Bodies surf_ruled(const TopoDS_Solid& shape, const std::vector<TopoDS_Edge>& edges, double length, uint32_t mode, double dx, double dy, double dz);
Bodies surf_extend(const TopoDS_Solid& shape, const std::vector<TopoDS_Edge>& edges, double length);
Bodies surf_knit(const std::vector<TopoDS_Solid>& shapes, double tolerance);
// The part of `shape` on one side of `tool`.
Bodies surf_trim(const TopoDS_Solid& shape, const TopoDS_Solid& tool, bool other);
Bodies surf_cut(const TopoDS_Solid& solid, const TopoDS_Solid& tool, bool other);
Bodies surf_untrim(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces, bool holes_only);
Bodies surf_pieces(const TopoDS_Solid& shape, const std::vector<TopoDS_Solid>& tools);
Bodies freeform(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& face, rust::Slice<const double> bumps);
// The solid a surface sweeps over.
Bodies surf_prism(const TopoDS_Solid& shape, double dx, double dy, double dz);
// Mendy CAD: does OCCT find the solid sound? And the solid mended, if it
// can be (empty when it cannot).
bool solid_valid(const TopoDS_Solid& shape);
// Mendy CAD (ffi.cpp): drop kept triangulations an operation left stale.
void drop_stale(const TopoDS_Shape& shape);
Bodies solid_fixed(const TopoDS_Solid& shape);
// Coordinates of points all over it.
rust::Vec<double> points_on(const TopoDS_Solid& shape);
// A large flat face.
Bodies surf_plane(double ox, double oy, double oz, double nx, double ny, double nz, double size);
// 0 bend, 1 twist, 2 taper, 3 stretch. `n`: origin, x, z (nine numbers), then the planes
// it happens between, the one that stays, and the amount.
Bodies flex(const TopoDS_Solid& shape, uint32_t kind, rust::Slice<const double> n);
// 0 point: the point, the push, the radius, the stiffness power. 1 curve to curve: the
// radius, the power, the spacing, then pairs of samples (six numbers: from, to).
Bodies deform(const TopoDS_Solid& shape, uint32_t kind, rust::Slice<const double> n);
// Draft: pull direction, a point and the normal of the neutral plane, the angle (radians).
Bodies draft_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces, rust::Slice<const double> n);
// Split Line: the faces (all if none) divided where `tool` crosses them.
Bodies split_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces, const TopoDS_Solid& tool);
// The shortest distance between two bodies; the points into `pts` (six numbers).
double solid_distance(const TopoDS_Solid& a, const TopoDS_Solid& b, rust::Slice<double> pts);
// The way out of the body at the place nearest `at` (into `out`); the distance to it.
double normal_near(const TopoDS_Solid& shape, rust::Slice<const double> at, rust::Slice<double> out);
// Projected Curve: the edges carried along a direction onto the faces.
std::unique_ptr<std::vector<TopoDS_Edge>> project_edges(const std::vector<TopoDS_Edge>& edges, const std::vector<TopoDS_Face>& faces, double dx, double dy, double dz);
// Move Face: the faces offset along their normals by `by`, the rest following.
Bodies offset_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces, double by);

} // namespace cadrum
