// Mendy CAD additions to cadrum: open surfaces, face removal, wrapping.

#include "cadrum/src/surface.h"

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Defeaturing.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <Precision.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepFill.hxx>
#include <BRepGProp.hxx>
#include <GeomAdaptor_Surface.hxx>
#include <BRepGProp_Domain.hxx>
#include <BRepGProp_Face.hxx>
#include <BRepGProp_Vinert.hxx>
#include <BRepLib.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_Curve.hxx>
#include <Geom2d_Line.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepFilletAPI_MakeFillet.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <ShapeFix_Face.hxx>
#include <BRepOffset_Mode.hxx>
#include <GeomAbs_JoinType.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_Surface.hxx>
#include <Poly_PolygonOnTriangulation.hxx>
#include <Poly_Triangulation.hxx>
#include <NCollection_HArray1.hxx>
#include <OSD_Parallel.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Shell.hxx>
#include <gp_Ax3.hxx>
#include <gp_Dir2d.hxx>
#include <gp_Pln.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Mat.hxx>
#include <gp_Vec.hxx>
#include <gp_Vec2d.hxx>
#include <gp_XY.hxx>
#include <gp_XYZ.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_Circle.hxx>
#include <Geom_Line.hxx>
#include <Geom_Plane.hxx>
#include <Geom_SphericalSurface.hxx>
#include <Geom_ToroidalSurface.hxx>
#include <ShapeFix_Shell.hxx>
#include <ShapeFix_Solid.hxx>
#include <ShapeFix_Wire.hxx>
#include <ElCLib.hxx>
#include <NCollection_Array1.hxx>
#include <algorithm>
#include <map>
#include <utility>
#include <array>
#include <cmath>
#include <tuple>
#include <stdexcept>

namespace cadrum {

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;
using ShapeList = NCollection_List<TopoDS_Shape>;
using AncestorMap = NCollection_IndexedDataMap<TopoDS_Shape, ShapeList, TopTools_ShapeMapHasher>;

// A shell as a TopoDS_Solid: a real solid when closed, else a mere carrier
// that must not be given to booleans.
static TopoDS_Solid carry(TopoDS_Shell shell) {
    if (BRep_Tool::IsClosed(shell)) {
        shell.Closed(true);
        BRepBuilderAPI_MakeSolid maker(shell);
        if (maker.IsDone()) {
            TopoDS_Solid solid = maker.Solid();
            BRepLib::OrientClosedSolid(solid);
            return solid;
        }
    }
    BRep_Builder builder;
    TopoDS_Solid solid;
    builder.MakeSolid(solid);
    builder.Add(solid, shell);
    return solid;
}

std::unique_ptr<std::vector<TopoDS_Solid>> make_surface_prism(const std::vector<TopoDS_Wire>& wires, double dx, double dy, double dz) {
    const gp_Vec dir(dx, dy, dz);
    if (dir.Magnitude() < 1e-7) throw std::runtime_error("direction is zero-length");
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (const TopoDS_Wire& w : wires) {
        BRepPrimAPI_MakePrism prism(w, dir);
        if (!prism.IsDone()) throw std::runtime_error("the surface could not be extruded");
        for (TopExp_Explorer x(prism.Shape(), TopAbs_SHELL); x.More(); x.Next()) {
            BRep_Builder builder;
            TopoDS_Solid solid;
            builder.MakeSolid(solid);
            builder.Add(solid, x.Current());
            out->push_back(solid);
        }
    }
    if (out->empty()) throw std::runtime_error("nothing to extrude");
    return out;
}

std::unique_ptr<std::vector<TopoDS_Solid>> make_mesh_body(rust::Slice<const double> points, rust::Slice<const uint32_t> triangles) {
    BRep_Builder builder;
    auto at = [&](uint32_t i) { return gp_Pnt(points[3 * size_t(i)], points[3 * size_t(i) + 1], points[3 * size_t(i) + 2]); };
    for (uint32_t i : triangles) {
        if (3 * size_t(i) + 2 >= points.size()) throw std::runtime_error("a triangle has no points");
    }
    std::vector<TopoDS_Vertex> vertices(points.size() / 3);
    std::map<std::pair<uint32_t, uint32_t>, TopoDS_Edge> edges;
    TopoDS_Shell shell;
    builder.MakeShell(shell);
    for (size_t t = 0; t + 2 < triangles.size(); t += 3) {
        const gp_Pnt p[3] = {at(triangles[t]), at(triangles[t + 1]), at(triangles[t + 2])};
        const gp_Vec n = gp_Vec(p[0], p[1]).Crossed(gp_Vec(p[0], p[2]));
        if (n.Magnitude() < 1e-14) continue;
        TopoDS_Wire wire;
        builder.MakeWire(wire);
        for (int k = 0; k < 3; ++k) {
            const uint32_t i = triangles[t + k], j = triangles[t + (k + 1) % 3];
            for (uint32_t v : {i, j}) {
                if (vertices[v].IsNull()) builder.MakeVertex(vertices[v], at(v), 1e-7);
            }
            auto found = edges.find({std::min(i, j), std::max(i, j)});
            if (found == edges.end()) {
                BRepBuilderAPI_MakeEdge maker(vertices[std::min(i, j)], vertices[std::max(i, j)]);
                if (!maker.IsDone()) throw std::runtime_error("an edge could not be made");
                found = edges.insert({{std::min(i, j), std::max(i, j)}, maker.Edge()}).first;
            }
            builder.Add(wire, found->second.Oriented(i < j ? TopAbs_FORWARD : TopAbs_REVERSED));
        }
        wire.Closed(true);
        BRepBuilderAPI_MakeFace face(gp_Pln(p[0], gp_Dir(n)), wire, true);
        if (!face.IsDone()) throw std::runtime_error("a triangle could not be made");
        builder.Add(shell, face.Face());
    }
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    const TopoDS_Solid rough = carry(shell);
    // Flat parts become one face. If that fails, the triangles remain.
    try {
        ShapeUpgrade_UnifySameDomain unify(rough, true, true, false);
        unify.SetAngularTolerance(1e-4);
        unify.SetLinearTolerance(1e-5);
        unify.Build();
        TopExp_Explorer x(unify.Shape(), TopAbs_SOLID);
        if (x.More() && BRep_Tool::IsClosed(rough) == BRep_Tool::IsClosed(x.Current())) {
            out->push_back(TopoDS::Solid(x.Current()));
        }
    } catch (const Standard_Failure&) {
    }
    if (out->empty()) out->push_back(rough);
    return out;
}

// A solid from a boundary given as numbers (a fitted mesh's: mendy-meshfit).
// vertices: x y z each. edges: from edge_at[i] in edge_data, kind (0 line,
// 1 circle, 2 B-spline), start, end, then: a line's origin, direction and
// length; a circle's centre, axis, reference direction and radius; a
// B-spline's degree, pole and knot counts, poles and knots (each knot as
// often as it counts). faces: from face_at[i] in face_data, kind (0 plane,
// 1 cylinder, 2 cone, 3 sphere, 4 torus), same sense, origin, axis,
// reference direction, two numbers (radius and half angle; major and minor
// radius), the count of loops, and each loop as its count of edges and
// (edge, forward) for each.
std::unique_ptr<std::vector<TopoDS_Solid>> make_brep_body(rust::Slice<const double> vertices, rust::Slice<const double> edge_data, rust::Slice<const uint32_t> edge_at, rust::Slice<const double> face_data, rust::Slice<const uint32_t> face_at, double tolerance) {
    BRep_Builder builder;
    const double tol = std::max(tolerance, 1e-7);
    auto pnt = [](const double* d) { return gp_Pnt(d[0], d[1], d[2]); };
    auto dir = [](const double* d) { return gp_Dir(d[0], d[1], d[2]); };
    std::vector<TopoDS_Vertex> verts(vertices.size() / 3);
    for (size_t i = 0; i < verts.size(); ++i) builder.MakeVertex(verts[i], pnt(&vertices[3 * i]), tol);
    std::vector<TopoDS_Edge> edges;
    for (size_t i = 0; i < edge_at.size(); ++i) {
        const double* d = &edge_data[edge_at[i]];
        const int kind = int(d[0]);
        const size_t a = size_t(d[1]), b = size_t(d[2]);
        if (a >= verts.size() || b >= verts.size()) throw std::runtime_error("an edge names a vertex that is not there");
        const TopoDS_Vertex& va = verts[a];
        const TopoDS_Vertex& vb = verts[b];
        Handle(Geom_Curve) curve;
        double first = 0.0, last = 0.0;
        if (kind == 0) {
            curve = new Geom_Line(pnt(d + 3), dir(d + 6));
            last = d[9];
        } else if (kind == 1) {
            gp_Circ c(gp_Ax2(pnt(d + 3), dir(d + 6), dir(d + 9)), d[12]);
            curve = new Geom_Circle(c);
            first = ElCLib::Parameter(c, BRep_Tool::Pnt(va));
            last = a == b ? first + 2.0 * M_PI : ElCLib::Parameter(c, BRep_Tool::Pnt(vb));
            while (last <= first + 1e-12) last += 2.0 * M_PI;
        } else if (kind == 2) {
            const int degree = int(d[3]);
            const int np = int(d[4]), nk = int(d[5]);
            if (np < 2 || nk < np + degree + 1) throw std::runtime_error("a B-spline edge is not whole");
            NCollection_Array1<gp_Pnt> poles(1, np);
            for (int k = 0; k < np; ++k) poles.SetValue(k + 1, pnt(d + 6 + 3 * k));
            const double* knots = d + 6 + 3 * np;
            std::vector<double> uk;
            std::vector<int> mult;
            for (int k = 0; k < nk; ++k) {
                if (!uk.empty() && std::abs(knots[k] - uk.back()) < 1e-12) {
                    ++mult.back();
                } else {
                    uk.push_back(knots[k]);
                    mult.push_back(1);
                }
            }
            NCollection_Array1<double> ku(1, int(uk.size()));
            NCollection_Array1<int> km(1, int(uk.size()));
            for (size_t k = 0; k < uk.size(); ++k) {
                ku.SetValue(int(k) + 1, uk[k]);
                km.SetValue(int(k) + 1, mult[k]);
            }
            Handle(Geom_BSplineCurve) bs = new Geom_BSplineCurve(poles, ku, km, degree);
            curve = bs;
            first = bs->FirstParameter();
            last = bs->LastParameter();
        } else {
            throw std::runtime_error("an edge of an unknown kind");
        }
        BRepBuilderAPI_MakeEdge maker(curve, va, vb, first, last);
        if (!maker.IsDone()) throw std::runtime_error("an edge could not be made");
        edges.push_back(maker.Edge());
    }
    std::vector<TopoDS_Face> faces;
    for (size_t i = 0; i < face_at.size(); ++i) {
        const double* d = &face_data[face_at[i]];
        const int kind = int(d[0]);
        const bool same = d[1] > 0.5;
        const gp_Ax3 frame(pnt(d + 2), dir(d + 5), dir(d + 8));
        Handle(Geom_Surface) surface;
        switch (kind) {
            case 0: surface = new Geom_Plane(frame); break;
            case 1: surface = new Geom_CylindricalSurface(frame, d[11]); break;
            case 2: surface = new Geom_ConicalSurface(frame, d[12], d[11]); break;
            case 3: surface = new Geom_SphericalSurface(frame, d[11]); break;
            case 4: surface = new Geom_ToroidalSurface(frame, d[11], d[12]); break;
            default: throw std::runtime_error("a face of an unknown kind");
        }
        const int loops = int(d[13]);
        if (loops == 0) {
            // A surface closed on itself all round: a sphere or a torus.
            TopoDS_Face whole = BRepBuilderAPI_MakeFace(surface, Precision::Confusion()).Face();
            if (!same) whole.Reverse();
            faces.push_back(whole);
            continue;
        }
        TopoDS_Face face;
        builder.MakeFace(face, surface, tol);
        // The loops run round the face as it faces out of the solid: a face
        // against its surface's normal is turned before they go in.
        if (!same) face.Orientation(TopAbs_REVERSED);
        size_t at = 14;
        for (int l = 0; l < loops; ++l) {
            const int n = int(d[at++]);
            TopoDS_Wire wire;
            builder.MakeWire(wire);
            for (int k = 0; k < n; ++k) {
                const size_t e = size_t(d[at]);
                const bool forward = d[at + 1] > 0.5;
                at += 2;
                if (e >= edges.size()) throw std::runtime_error("a face names an edge that is not there");
                builder.Add(wire, edges[e].Oriented(forward ? TopAbs_FORWARD : TopAbs_REVERSED));
            }
            wire.Closed(true);
            builder.Add(face, wire);
        }
        // The curves of its edges on its surface, a seam where a round
        // surface closes, its loops the right way round.
        ShapeFix_Face fix(face);
        fix.SetPrecision(tol);
        fix.Perform();
        faces.push_back(fix.Face());
    }
    // Fixing a face may give it edges of its own: sewn back together where
    // they meet. A lone face closed on itself is a shell already.
    TopoDS_Shape sewn;
    if (faces.size() == 1) {
        TopoDS_Shell lone;
        builder.MakeShell(lone);
        builder.Add(lone, faces[0]);
        sewn = lone;
    } else {
        BRepBuilderAPI_Sewing sew(std::max(10.0 * tol, 1e-4));
        for (const TopoDS_Face& f : faces) sew.Add(f);
        sew.Perform();
        sewn = sew.SewedShape();
    }
    TopoDS_Compound shell;
    builder.MakeCompound(shell);
    ShapeFix_Shell fixShell;
    fixShell.SetPrecision(tol);
    for (TopExp_Explorer x(sewn, TopAbs_SHELL); x.More(); x.Next()) {
        fixShell.Init(TopoDS::Shell(x.Current()));
        fixShell.Perform();
        for (TopExp_Explorer y(fixShell.Shape(), TopAbs_SHELL); y.More(); y.Next()) builder.Add(shell, y.Current());
    }
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(shell, TopAbs_SHELL); x.More(); x.Next()) {
        TopoDS_Solid solid = carry(TopoDS::Shell(x.Current()));
        ShapeFix_Solid fixSolid(solid);
        fixSolid.SetPrecision(tol);
        fixSolid.Perform();
        // Facets fitted to one plane, or one cylinder, are one face.
        ShapeUpgrade_UnifySameDomain unify(fixSolid.Solid(), true, true, false);
        unify.SetLinearTolerance(tol);
        unify.Build();
        for (TopExp_Explorer y(unify.Shape(), TopAbs_SOLID); y.More(); y.Next()) out->push_back(TopoDS::Solid(y.Current()));
    }
    if (out->empty()) throw std::runtime_error("no solid came of the faces");
    return out;
}

std::unique_ptr<std::vector<TopoDS_Solid>> remove_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces) {
    ShapeMap gone, kept, taken;
    for (const TopoDS_Face& f : faces) gone.Add(f);
    AncestorMap owners;
    TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, owners);
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        if (!gone.Contains(x.Current())) kept.Add(x.Current());
    }
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (int i = 1; i <= kept.Extent(); ++i) {
        if (taken.Contains(kept(i))) continue;
        // Everything joined to this face through shared edges.
        std::vector<TopoDS_Shape> todo;
        todo.push_back(kept(i));
        taken.Add(kept(i));
        BRep_Builder builder;
        TopoDS_Shell shell;
        builder.MakeShell(shell);
        while (!todo.empty()) {
            TopoDS_Shape face = todo.back();
            todo.pop_back();
            builder.Add(shell, face);
            for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) {
                if (!owners.Contains(e.Current())) continue;
                for (ShapeList::Iterator n(owners.FindFromKey(e.Current())); n.More(); n.Next()) {
                    const int at = kept.FindIndex(n.Value());
                    if (at > 0 && !taken.Contains(n.Value())) {
                        taken.Add(n.Value());
                        todo.push_back(kept(at));
                    }
                }
            }
        }
        out->push_back(carry(shell));
    }
    return out;
}

std::unique_ptr<std::vector<TopoDS_Solid>> heal_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces) {
    BRepAlgoAPI_Defeaturing maker;
    maker.SetShape(shape);
    for (const TopoDS_Face& f : faces) maker.AddFaceToRemove(f);
    maker.SetToFillHistory(false);
    maker.Build();
    // A gap that cannot be closed is only a warning, and the face stays.
    const char* open = "the neighbouring faces do not close the gap";
    if (!maker.IsDone() || maker.HasErrors()) throw std::runtime_error(open);
    ShapeMap left;
    TopExp::MapShapes(maker.Shape(), TopAbs_FACE, left);
    for (const TopoDS_Face& f : faces) {
        if (left.Contains(f)) throw std::runtime_error(open);
    }
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(maker.Shape(), TopAbs_SOLID); x.More(); x.Next()) out->push_back(TopoDS::Solid(x.Current()));
    if (out->empty()) throw std::runtime_error("no solid is left");
    return out;
}

bool edge_is_seam(const TopoDS_Edge& edge, const TopoDS_Face& face) {
    return BRep_Tool::Degenerated(edge) || BRep_Tool::IsClosed(edge, face);
}

bool solid_is_closed(const TopoDS_Solid& shape) {
    return guarded_or<bool>(false, [&]() -> bool {
    for (TopExp_Explorer x(shape, TopAbs_SHELL); x.More(); x.Next()) {
        if (!BRep_Tool::IsClosed(x.Current())) return false;
    }
    return true;
    });
}

std::unique_ptr<TopoDS_Solid> solid_share(const TopoDS_Solid& shape) {
    return std::make_unique<TopoDS_Solid>(shape);
}

bool solid_same(const TopoDS_Solid& a, const TopoDS_Solid& b) {
    return a.IsSame(b);
}

// `data`: for each piece of the closed loop its point count, then that many
// (angle, height) pairs. Two points make a straight line.
static std::vector<TopoDS_Edge> loop_on(const opencascade::handle<Geom_Surface>& surface, rust::Slice<const double> data) {
    std::vector<TopoDS_Edge> out;
    // Angles and heights are not alike: a curve fitted through them leans
    // the wrong way and can cross the letter's own straight sides. It is
    // fitted where an angle counts as the arc length it makes, and brought
    // back (a B-spline goes along with its poles).
    double k = 1.0;
    if (auto c = opencascade::handle<Geom_CylindricalSurface>::DownCast(surface)) k = c->Radius();
    if (auto c = opencascade::handle<Geom_ConicalSurface>::DownCast(surface)) k = std::max(c->RefRadius(), 1e-3);
    size_t at = 0;
    while (at < data.size()) {
        const int n = static_cast<int>(data[at++]);
        if (n < 2 || at + 2 * static_cast<size_t>(n) > data.size()) throw std::runtime_error("malformed loop");
        auto point = [&](int i) { return gp_Pnt2d(data[at + 2 * static_cast<size_t>(i)], data[at + 2 * static_cast<size_t>(i) + 1]); };
        TopoDS_Edge edge;
        if (n == 2) {
            const gp_Pnt2d a = point(0), b = point(1);
            opencascade::handle<Geom2d_Curve> line = new Geom2d_Line(a, gp_Dir2d(b.X() - a.X(), b.Y() - a.Y()));
            BRepBuilderAPI_MakeEdge maker(line, surface, 0.0, a.Distance(b));
            if (!maker.IsDone()) throw std::runtime_error("a line could not be wrapped");
            edge = maker.Edge();
        } else {
            auto even = [&](int i) { const gp_Pnt2d p = point(i); return gp_Pnt2d(p.X() * k, p.Y()); };
            opencascade::handle<NCollection_HArray1<gp_Pnt2d>> pts = new NCollection_HArray1<gp_Pnt2d>(1, n);
            for (int i = 0; i < n; ++i) pts->SetValue(i + 1, even(i));
            Geom2dAPI_Interpolate fit(pts, false, 1e-9);
            // End tangents from the parabola through three points.
            auto slope = [&](int a, int b, int c) {
                const gp_Pnt2d p = even(a), q = even(b), r = even(c);
                return gp_Vec2d((4 * q.X() - 3 * p.X() - r.X()) / 2, (4 * q.Y() - 3 * p.Y() - r.Y()) / 2);
            };
            const gp_Vec2d first = slope(0, 1, 2), last = slope(n - 1, n - 2, n - 3).Reversed();
            if (first.Magnitude() > 1e-9 && last.Magnitude() > 1e-9) fit.Load(first, last, true);
            fit.Perform();
            if (!fit.IsDone()) throw std::runtime_error("a curve could not be wrapped");
            opencascade::handle<Geom2d_BSplineCurve> bent = fit.Curve();
            for (int i = 1; i <= bent->NbPoles(); ++i) {
                const gp_Pnt2d p = bent->Pole(i);
                bent->SetPole(i, gp_Pnt2d(p.X() / k, p.Y()));
            }
            // Through the raw pointer: GCC 11 rejects the handle upcast here.
            opencascade::handle<Geom2d_Curve> curve = bent.get();
            BRepBuilderAPI_MakeEdge maker(curve, surface);
            if (!maker.IsDone()) throw std::runtime_error("a curve could not be wrapped");
            edge = maker.Edge();
        }
        BRepLib::BuildCurve3d(edge, 1e-6);
        out.push_back(edge);
        at += 2 * static_cast<size_t>(n);
    }
    return out;
}

// The face of the loop on the first surface, made thick up to the second
// (they are parallel): OCCT offsets a cylinder or cone exactly, and its sides
// come out sound, where sewing ruled sides between two copies of the loop
// can leave gaps along curved letters.
static std::unique_ptr<TopoDS_Solid> thickened(const opencascade::handle<Geom_Surface>& surface, const opencascade::handle<Geom_Surface>& other, rust::Slice<const double> data) {
    // Toward the other surface, as far as it is: the same parameters lie on
    // the same normal of both, and a cone's normal may point in or out.
    if (data.size() < 3) return nullptr;
    gp_Pnt p0, p1;
    gp_Vec du, dv;
    surface->D1(data[1], data[2], p0, du, dv);
    other->D0(data[1], data[2], p1);
    const gp_Vec n = du.Crossed(dv);
    if (n.Magnitude() < 1e-12) return nullptr;
    const gp_Vec across(p0, p1);
    const double thickness = across.Dot(n) / n.Magnitude();
    std::vector<TopoDS_Edge> loop = loop_on(surface, data);
    BRepBuilderAPI_MakeWire wire;
    for (const TopoDS_Edge& e : loop) wire.Add(e);
    if (!wire.IsDone()) return nullptr;
    BRepBuilderAPI_MakeFace face(surface, wire.Wire(), true);
    if (!face.IsDone()) return nullptr;
    // The edges were made from curves in the surface's parameters: their
    // curves in space and tolerances made to agree, and the face mended.
    TopoDS_Face made = face.Face();
    BRepLib::SameParameter(made, 1e-5, true);
    ShapeFix_Face fix(made);
    fix.Perform();
    made = fix.Face();
    GProp_GProps sheet;
    BRepGProp::SurfaceProperties(made, sheet);
    BRepOffset_MakeOffset maker;
    maker.Initialize(made, thickness, 1e-6, BRepOffset_Skin, false, false, GeomAbs_Intersection, true);
    maker.MakeOffsetShape();
    if (!maker.IsDone()) return nullptr;
    for (TopExp_Explorer x(maker.Shape(), TopAbs_SOLID); x.More(); x.Next()) {
        TopoDS_Solid solid = TopoDS::Solid(x.Current());
        BRepLib::OrientClosedSolid(solid);
        // Sound, and about as much as the face times the thickness (on a
        // cone the offset of curved sides can come out sound but wrong).
        GProp_GProps g;
        BRepGProp::VolumeProperties(solid, g);
        const double want = sheet.Mass() * std::abs(thickness);
        if (BRepCheck_Analyzer(solid).IsValid() && std::abs(g.Mass() - want) < 0.2 * want) return std::make_unique<TopoDS_Solid>(solid);
    }
    return nullptr;
}

static std::unique_ptr<TopoDS_Solid> wrapped(const opencascade::handle<Geom_Surface> surfaces[2], rust::Slice<const double> data) {
    try {
        if (auto solid = thickened(surfaces[0], surfaces[1], data)) return solid;
    } catch (...) {
    }
    BRepBuilderAPI_Sewing sewing(1e-4);
    std::vector<TopoDS_Edge> loops[2];
    for (int i = 0; i < 2; ++i) {
        const opencascade::handle<Geom_Surface>& surface = surfaces[i];
        loops[i] = loop_on(surface, data);
        BRepBuilderAPI_MakeWire wire;
        for (const TopoDS_Edge& e : loops[i]) wire.Add(e);
        if (!wire.IsDone()) throw std::runtime_error("the loop does not close");
        BRepBuilderAPI_MakeFace face(surface, wire.Wire(), true);
        if (!face.IsDone()) throw std::runtime_error("the wrapped face could not be made");
        sewing.Add(face.Face());
    }
    for (size_t i = 0; i < loops[0].size(); ++i) sewing.Add(BRepFill::Face(loops[0][i], loops[1][i]));
    sewing.Perform();
    TopExp_Explorer x(sewing.SewedShape(), TopAbs_SHELL);
    if (!x.More()) throw std::runtime_error("the wrapped shape is not closed");
    TopoDS_Shell shell = TopoDS::Shell(x.Current());
    x.Next();
    if (x.More() || !BRep_Tool::IsClosed(shell)) throw std::runtime_error("the wrapped shape is not closed");
    return std::make_unique<TopoDS_Solid>(carry(shell));
}

std::unique_ptr<TopoDS_Solid> make_wrapped(double ox, double oy, double oz, double zx, double zy, double zz, double xx, double xy, double xz, double r1, double r2, rust::Slice<const double> data) {
    const gp_Ax3 ax(gp_Pnt(ox, oy, oz), gp_Dir(zx, zy, zz), gp_Dir(xx, xy, xz));
    const opencascade::handle<Geom_Surface> surfaces[2] = {new Geom_CylindricalSurface(ax, r1), new Geom_CylindricalSurface(ax, r2)};
    return wrapped(surfaces, data);
}

std::unique_ptr<TopoDS_Solid> make_wrapped_cone(double ox, double oy, double oz, double zx, double zy, double zz, double xx, double xy, double xz, double radius, double semi, double t1, double t2, rust::Slice<const double> data) {
    opencascade::handle<Geom_Surface> surfaces[2];
    const double t[2] = {t1, t2};
    for (int i = 0; i < 2; ++i) {
        // Parallel cones: the same parameters lie on the same normal.
        const gp_Dir z(zx, zy, zz);
        const gp_Pnt o = gp_Pnt(ox, oy, oz).Translated(gp_Vec(z) * (-t[i] * std::sin(semi)));
        surfaces[i] = new Geom_ConicalSurface(gp_Ax3(o, z, gp_Dir(xx, xy, xz)), semi, radius + t[i] * std::cos(semi));
    }
    return wrapped(surfaces, data);
}

static TopoDS_Shell shell_of(const TopoDS_Solid& shape) {
    TopExp_Explorer x(shape, TopAbs_SHELL);
    if (!x.More()) throw std::runtime_error("there is no surface");
    return TopoDS::Shell(x.Current());
}

std::unique_ptr<TopoDS_Solid> surface_fillet(const TopoDS_Solid& shape, const std::vector<TopoDS_Edge>& edges, double radius, bool chamfer) {
    const TopoDS_Shell shell = shell_of(shape);
    TopoDS_Shape made;
    if (chamfer) {
        BRepFilletAPI_MakeChamfer maker(shell);
        for (const TopoDS_Edge& e : edges) maker.Add(radius, e);
        maker.Build();
        if (!maker.IsDone()) throw std::runtime_error("the chamfer does not fit");
        made = maker.Shape();
    } else {
        BRepFilletAPI_MakeFillet maker(shell);
        for (const TopoDS_Edge& e : edges) maker.Add(radius, e);
        maker.Build();
        if (!maker.IsDone()) throw std::runtime_error("the fillet does not fit");
        made = maker.Shape();
    }
    TopExp_Explorer x(made, TopAbs_SHELL);
    if (!x.More()) throw std::runtime_error("nothing is left of the surface");
    return std::make_unique<TopoDS_Solid>(carry(TopoDS::Shell(x.Current())));
}

std::unique_ptr<std::vector<TopoDS_Solid>> thicken(const TopoDS_Solid& shape, double thickness) {
    BRepOffset_MakeOffset maker;
    maker.Initialize(shell_of(shape), thickness, 1e-6, BRepOffset_Skin, false, false, GeomAbs_Intersection, true);
    maker.MakeOffsetShape();
    if (!maker.IsDone()) throw std::runtime_error("the surface cannot be thickened so much");
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(maker.Shape(), TopAbs_SOLID); x.More(); x.Next()) {
        TopoDS_Solid solid = TopoDS::Solid(x.Current());
        BRepLib::OrientClosedSolid(solid);
        out->push_back(solid);
    }
    if (out->empty()) {
        for (TopExp_Explorer x(maker.Shape(), TopAbs_SHELL); x.More(); x.Next()) out->push_back(carry(TopoDS::Shell(x.Current())));
    }
    if (out->empty()) throw std::runtime_error("the surface cannot be thickened so much");
    return out;
}

// OCCT's own volume integration takes too few points along
// splines: an extruded ellipse of 72 spans came out 0.5% too small, and the
// variants with a tolerance were far worse. Faces with a spline surface or a
// spline boundary are therefore integrated here, over a triangulation of their
// parameters but on the exact surface. What lies between the triangulation and
// the exact boundary curves is added.
namespace {

class FaceVolume : public GProp_GProps {
public:
    FaceVolume(const TopoDS_Face& face, const gp_Pnt& apex) : GProp_GProps(apex), apex_(apex) {
        TopoDS_Face own = TopoDS::Face(face.Oriented(TopAbs_FORWARD));
        TopLoc_Location loc;
        // The triangulation that is shown will do. If there is none, a copy of
        // the face gets one, so that the face itself stays as it was.
        opencascade::handle<Poly_Triangulation> mesh = BRep_Tool::Triangulation(own, loc);
        if (mesh.IsNull() || !mesh->HasUVNodes()) {
            own = TopoDS::Face(BRepBuilderAPI_Copy(face, false, false).Shape().Oriented(TopAbs_FORWARD));
            Bnd_Box box;
            BRepBndLib::Add(own, box, false);
            if (box.IsVoid()) return;
            mesh_all(own, std::max(std::sqrt(box.SquareExtent()) * 2e-3, 1e-6), 0.2, false, false);
            mesh = BRep_Tool::Triangulation(own, loc);
        }
        surface_ = BRep_Tool::Surface(own);
        if (mesh.IsNull() || surface_.IsNull() || !mesh->HasUVNodes()) return;
        near_.Load(surface_);
        const GeomAbs_SurfaceType kind = BRepAdaptor_Surface(face, false).GetType();
        const int fine = kind == GeomAbs_SurfaceOfExtrusion ? 1 : 0;
        // The triangles of a face that goes all the way round run over the
        // seam: a corner there belongs to one side of it or to the other,
        // whichever is nearer to the rest.
        double u1 = 0.0, u2 = 0.0, v1 = 0.0, v2 = 0.0;
        surface_->Bounds(u1, u2, v1, v2);
        round_ = gp_XY(surface_->IsUPeriodic() ? surface_->UPeriod() : surface_->IsUClosed() ? u2 - u1 : 0.0, surface_->IsVPeriodic() ? surface_->VPeriod() : surface_->IsVClosed() ? v2 - v1 : 0.0);
        low_ = gp_XY(u1, v1);
        wrap_ = gp_XY(surface_->IsUPeriodic() ? 0.0 : round_.X(), surface_->IsVPeriodic() ? 0.0 : round_.Y());
        for (int i = 1; i <= mesh->NbTriangles(); ++i) {
            int a = 0, b = 0, c = 0;
            mesh->Triangle(i).Get(a, b, c);
            const gp_XYZ from = mesh->Node(a).XYZ();
            drawn_ += (mesh->Node(b).XYZ() - from).Crossed(mesh->Node(c).XYZ() - from).Modulus() / 2.0;
        }
        // How far off a triangle may be: together a millionth or so.
        const double size = std::sqrt(drawn_) + apex.Distance(mesh->Node(1).Transformed(loc.Transformation()));
        off_ = 1e-6 * drawn_ * size / std::sqrt(double(std::max(mesh->NbTriangles(), 1)));
        for (int i = 1; i <= mesh->NbTriangles(); ++i) {
            int a = 0, b = 0, c = 0;
            mesh->Triangle(i).Get(a, b, c);
            std::array<gp_XY, 3> t{mesh->UVNode(a).XY(), mesh->UVNode(b).XY(), mesh->UVNode(c).XY()};
            // A corner in a pole (of a ball, the tip of a cone) is there for
            // all of the way round: what lies under it is no triangle but
            // goes straight up from the two others.
            const auto pole = std::find_if(t.begin(), t.end(), [&](const gp_XY& x) { return is_pole(x); });
            if (pole != t.end()) std::rotate(t.begin(), pole, t.end());
            const bool tip = pole != t.end() && !is_pole(t[1]) && !is_pole(t[2]);
            const gp_XY p = t[1], q = beside(t[2], p);
            if (tip) {
                const gp_XY over_p(p.X(), t[0].Y()), over_q(q.X(), t[0].Y());
                divided(p, q, over_q, fine);
                divided(p, over_q, over_p, fine);
            } else {
                divided(p, q, beside(t[0], p), fine);
            }
        }
        for (TopExp_Explorer x(own, TopAbs_EDGE); x.More(); x.Next()) boundary(TopoDS::Edge(x.Current()), own, mesh, loc);
        const double way = face.Orientation() == TopAbs_REVERSED ? -1.0 : 1.0;
        dim = sum_.volume * way;
        if (std::abs(sum_.volume) > 1e-20) g.SetXYZ(sum_.first / sum_.volume);
        const double xx = sum_.second[0] * way, yy = sum_.second[1] * way, zz = sum_.second[2] * way, xy = sum_.second[3] * way, xz = sum_.second[4] * way, yz = sum_.second[5] * way;
        inertia = gp_Mat(yy + zz, -xy, -xz, -xy, xx + zz, -yz, -xz, -yz, xx + yy);
        ok_ = true;
    }

    bool ok() const { return ok_; }
    double area() const { return sum_.area; }
    // What the triangles themselves cover, in space.
    double drawn() const { return drawn_; }

private:
    // Does going round there lead nowhere?
    bool is_pole(const gp_XY& uv) const {
        gp_Pnt p;
        gp_Vec du, dv;
        at(uv, p, du, dv);
        return du.SquareMagnitude() < 1e-16 * (1.0 + dv.SquareMagnitude());
    }

    // The same place, on the side of a seam that is nearer to another.
    gp_XY beside(gp_XY uv, const gp_XY& to) const {
        for (int k = 1; k <= 2; ++k) {
            const double all = round_.Coord(k), d = uv.Coord(k) - to.Coord(k);
            if (all > 0.0 && std::abs(d) > all * 0.5) uv.SetCoord(k, uv.Coord(k) - std::copysign(all, d));
        }
        return uv;
    }

    void at(gp_XY uv, gp_Pnt& p, gp_Vec& du, gp_Vec& dv) const {
        // (One that only closes ends there: past that it begins again.)
        for (int k = 1; k <= 2; ++k) {
            const double all = wrap_.Coord(k), d = uv.Coord(k) - low_.Coord(k);
            if (all > 0.0 && (d < 0.0 || d > all)) uv.SetCoord(k, uv.Coord(k) - std::floor(d / all) * all);
        }
        near_.D1(uv.X(), uv.Y(), p, du, dv);
    }

    // What is measured over a piece of the surface: thin pyramids from there
    // to the apex, their volume and its moments.
    struct Sum {
        double volume = 0.0, area = 0.0;
        gp_XYZ first{0.0, 0.0, 0.0};
        double second[6] = {0.0, 0.0, 0.0, 0.0, 0.0, 0.0};
        void add(const Sum& o) {
            volume += o.volume;
            area += o.area;
            first += o.first;
            for (int k = 0; k < 6; ++k) second[k] += o.second[k];
        }
    };

    void sample(Sum& sum, const gp_XY& uv, double weight) const {
        gp_Pnt p;
        gp_Vec du, dv;
        at(uv, p, du, dv);
        const gp_XYZ r = p.XYZ() - apex_.XYZ();
        const gp_XYZ n = du.XYZ().Crossed(dv.XYZ());
        const double flux = r.Dot(n) * weight;
        sum.area += n.Modulus() * weight;
        sum.volume += flux / 3.0;
        sum.first += r * (flux / 4.0);
        const double f = flux / 5.0;
        sum.second[0] += r.X() * r.X() * f;
        sum.second[1] += r.Y() * r.Y() * f;
        sum.second[2] += r.Z() * r.Z() * f;
        sum.second[3] += r.X() * r.Y() * f;
        sum.second[4] += r.X() * r.Z() * f;
        sum.second[5] += r.Y() * r.Z() * f;
    }

    void divided(const gp_XY& a, const gp_XY& b, const gp_XY& c, int times) {
        if (times == 0) return triangle(a, b, c);
        const gp_XY ab = (a + b) / 2.0, bc = (b + c) / 2.0, ca = (c + a) / 2.0;
        divided(a, ab, ca, times - 1);
        divided(ab, b, bc, times - 1);
        divided(ca, bc, c, times - 1);
        divided(ab, bc, ca, times - 1);
    }

    // Seven points, exact up to degree five.
    Sum rule(const gp_XY& a, const gp_XY& b, const gp_XY& c) const {
        Sum sum;
        const double area = std::abs((b - a).Crossed(c - a)) / 2.0;
        const double p[2] = {0.101286507323456, 0.470142064105115};
        const double w[2] = {0.125939180544827, 0.132394152788506};
        sample(sum, (a + b + c) / 3.0, area * 0.225);
        for (int k = 0; k < 2; ++k) {
            const double q = 1.0 - 2.0 * p[k];
            sample(sum, a * q + b * p[k] + c * p[k], area * w[k]);
            sample(sum, a * p[k] + b * q + c * p[k], area * w[k]);
            sample(sum, a * p[k] + b * p[k] + c * q, area * w[k]);
        }
        return sum;
    }

    // Halved on until halves tell the same as the whole: a spline of many
    // spans may have several of them within one triangle.
    void triangle(const gp_XY& a, const gp_XY& b, const gp_XY& c) { triangle(a, b, c, rule(a, b, c).volume, 0); }
    void triangle(const gp_XY& a, const gp_XY& b, const gp_XY& c, double whole, int deep) {
        const gp_XY ab = (a + b) / 2.0, bc = (b + c) / 2.0, ca = (c + a) / 2.0;
        const Sum part[4] = {rule(a, ab, ca), rule(ab, b, bc), rule(ca, bc, c), rule(ab, bc, ca)};
        if (deep >= 6 || std::abs(part[0].volume + part[1].volume + part[2].volume + part[3].volume - whole) < off_ / double(1 << deep)) {
            for (const Sum& p : part) sum_.add(p);
            return;
        }
        triangle(a, ab, ca, part[0].volume, deep + 1);
        triangle(ab, b, bc, part[1].volume, deep + 1);
        triangle(ca, bc, c, part[2].volume, deep + 1);
        triangle(ab, bc, ca, part[3].volume, deep + 1);
    }

    // The slivers between an edge and the sides of the triangles along it.
    void boundary(const TopoDS_Edge& edge, const TopoDS_Face& face, const opencascade::handle<Poly_Triangulation>& mesh, const TopLoc_Location& loc) {
        if (BRep_Tool::Degenerated(edge)) return;
        double from = 0.0, to = 0.0;
        const opencascade::handle<Geom2d_Curve> curve = BRep_Tool::CurveOnSurface(edge, face, from, to);
        const opencascade::handle<Poly_PolygonOnTriangulation> line = BRep_Tool::PolygonOnTriangulation(edge, mesh, loc);
        if (curve.IsNull() || line.IsNull() || !line->HasParameters()) return;
        // The face lies to the left of its edges.
        const double sign = edge.Orientation() == TopAbs_REVERSED ? 1.0 : -1.0;
        for (int i = 1; i < line->NbNodes(); ++i) {
            const double t0 = line->Parameter(i), t1 = line->Parameter(i + 1);
            const gp_XY a = beside(mesh->UVNode(line->Node(i)).XY(), curve->Value(t0).XY()), b = beside(mesh->UVNode(line->Node(i + 1)).XY(), curve->Value(t1).XY());
            // Another copy of a closed surface's seam: not the same place.
            const double side = (curve->Value(t1).XY() - curve->Value(t0).XY()).Modulus();
            if ((curve->Value(t0).XY() - a).Modulus() > side * 0.5 || (curve->Value(t1).XY() - b).Modulus() > side * 0.5) continue;
            sliver(curve, t0, t1, a, b, sign);
        }
    }

    // Between a chord and the curve over it, nine points; halved on as above.
    Sum strip(const opencascade::handle<Geom2d_Curve>& curve, double t0, double t1, const gp_XY& a, const gp_XY& b, double sign) const {
        Sum sum;
        const double at[3] = {0.112701665379258, 0.5, 0.887298334620742};
        const double weight[3] = {5.0 / 18.0, 8.0 / 18.0, 5.0 / 18.0};
        for (int j = 0; j < 3; ++j) {
            gp_Pnt2d point;
            gp_Vec2d slope;
            curve->D1(t0 + (t1 - t0) * at[j], point, slope);
            const gp_XY chord = a + (b - a) * at[j];
            const gp_XY across = point.XY() - chord;
            for (int k = 0; k < 3; ++k) {
                const double s = at[k];
                const gp_XY along = (b - a) * (1.0 - s) + slope.XY() * ((t1 - t0) * s);
                sample(sum, chord + across * s, sign * weight[j] * weight[k] * along.Crossed(across));
            }
        }
        return sum;
    }

    void sliver(const opencascade::handle<Geom2d_Curve>& curve, double t0, double t1, const gp_XY& a, const gp_XY& b, double sign) { sliver(curve, t0, t1, a, b, sign, strip(curve, t0, t1, a, b, sign).volume, 0); }
    void sliver(const opencascade::handle<Geom2d_Curve>& curve, double t0, double t1, const gp_XY& a, const gp_XY& b, double sign, double whole, int deep) {
        const double t = (t0 + t1) / 2.0;
        const gp_XY m = (a + b) / 2.0;
        const Sum p = strip(curve, t0, t, a, m, sign), q = strip(curve, t, t1, m, b, sign);
        if (deep >= 7 || std::abs(p.volume + q.volume - whole) < off_ * 0.1 / double(1 << deep)) {
            sum_.add(p);
            sum_.add(q);
            return;
        }
        sliver(curve, t0, t, a, m, sign, p.volume, deep + 1);
        sliver(curve, t, t1, m, b, sign, q.volume, deep + 1);
    }

    gp_Pnt apex_;
    opencascade::handle<Geom_Surface> surface_;
    // The same, remembering the span it was asked for last.
    GeomAdaptor_Surface near_;
    Sum sum_;
    double drawn_ = 0.0;
    // How far off one triangle may be; once around it, where the surface
    // begins, and where past its end it has to begin again.
    double off_ = 0.0;
    gp_XY round_{0.0, 0.0}, low_{0.0, 0.0}, wrap_{0.0, 0.0};
    bool ok_ = false;
};

// The browser has no threads.
#ifdef __wasm__
constexpr bool SINGLE = true;
#else
constexpr bool SINGLE = false;
#endif

// Does OCCT integrate this face well?
bool is_elementary(const TopoDS_Face& face) {
    switch (BRepAdaptor_Surface(face, false).GetType()) {
        case GeomAbs_Plane:
        case GeomAbs_Cylinder:
        case GeomAbs_Cone:
        case GeomAbs_Sphere:
        case GeomAbs_Torus:
            break;
        default:
            return false;
    }
    for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge& edge = TopoDS::Edge(x.Current());
        if (BRep_Tool::Degenerated(edge)) continue;
        switch (BRepAdaptor_Curve(edge).GetType()) {
            case GeomAbs_Line:
            case GeomAbs_Circle:
            case GeomAbs_Ellipse:
                break;
            default:
                return false;
        }
    }
    return true;
}

} // namespace

// Into `out`: volume, area, center of mass (3), and the moments of inertia
// about it (xx, yy, zz, xy, xz, yz as in the matrix).
void solid_mass(const TopoDS_Solid& shape, rust::Slice<double> out) {
    if (out.size() != 11) return;
    Bnd_Box box;
    BRepBndLib::Add(shape, box, false);
    gp_Pnt apex(0.0, 0.0, 0.0);
    if (!box.IsVoid()) {
        double x0, y0, z0, x1, y1, z1;
        box.Get(x0, y0, z0, x1, y1, z1);
        apex = gp_Pnt((x0 + x1) / 2.0, (y0 + y1) / 2.0, (z0 + z1) / 2.0);
    }
    // All faces must be measured from the same apex. (Each by itself, on all
    // cores: a loft of many spans takes a while.)
    std::vector<TopoDS_Face> faces;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face& face = TopoDS::Face(x.Current());
        if (face.Orientation() == TopAbs_FORWARD || face.Orientation() == TopAbs_REVERSED) faces.push_back(face);
    }
    std::vector<GProp_GProps> parts(faces.size(), GProp_GProps(apex));
    std::vector<double> areas(faces.size(), 0.0);
    std::vector<char> failed(faces.size(), 0);
    const auto one = [&](int i) {
        const TopoDS_Face& face = faces[size_t(i)];
        // Nothing may be thrown across threads.
        try {
            if (!is_elementary(face)) {
                const FaceVolume part(face, apex);
                // A triangulation that crosses the seam of a closed surface could
                // count parts of it more than once: it covers less in space. (Not
                // by what OCCT says of the face: around an extruded wing of 47
                // points that is itself off by a tenth.)
                if (part.ok() && std::abs(part.area() - part.drawn()) < 0.05 * part.drawn()) {
                    parts[size_t(i)] = part;
                    areas[size_t(i)] = part.area();
                    return;
                }
            }
            BRepGProp_Face surface(face);
            BRepGProp_Vinert part;
            part.SetLocation(apex);
            if (surface.NaturalRestriction()) {
                part.Perform(surface);
            } else {
                // Trimmed by curves (a round face with letters cut in): the
                // fixed rule misses by a little of all of it, the adaptive one
                // gets it.
                BRepGProp_Domain domain(face);
                if (is_elementary(face)) part.Perform(surface, domain);
                else part.Perform(surface, domain, 1e-6);
            }
            parts[size_t(i)] = part;
            GProp_GProps flat;
            BRepGProp::SurfaceProperties(face, flat);
            areas[size_t(i)] = flat.Mass();
        } catch (...) {
            failed[size_t(i)] = 1;
        }
    };
    OSD_Parallel::For(0, int(faces.size()), one, SINGLE || faces.size() < 4);
    if (std::find(failed.begin(), failed.end(), 1) != failed.end()) throw std::runtime_error("a face cannot be measured");
    GProp_GProps total(apex);
    double area = 0.0;
    for (size_t i = 0; i < faces.size(); ++i) {
        total.Add(parts[i]);
        area += areas[i];
    }
    const gp_Pnt c = total.CentreOfMass();
    const gp_Mat m = total.MatrixOfInertia();
    const double all[11] = {total.Mass(), area, c.X(), c.Y(), c.Z(), m.Value(1, 1), m.Value(2, 2), m.Value(3, 3), m.Value(1, 2), m.Value(1, 3), m.Value(2, 3)};
    std::copy(all, all + 11, out.begin());
}

namespace {

std::vector<GProp_GProps> properties(const std::vector<TopoDS_Face>& faces, bool volume) {
    std::vector<GProp_GProps> parts(faces.size());
    auto one = [&](int i) {
        // Nothing may be thrown across threads.
        try {
            const TopoDS_Face& face = faces[size_t(i)];
            if (volume) {
                if (face.Orientation() != TopAbs_FORWARD && face.Orientation() != TopAbs_REVERSED) return;
                // All of them as seen from the same place.
                BRepGProp_Face surface(face);
                BRepGProp_Vinert part;
                part.SetLocation(gp_Pnt(0.0, 0.0, 0.0));
                if (surface.NaturalRestriction()) {
                    part.Perform(surface);
                } else {
                    BRepGProp_Domain domain(face);
                    part.Perform(surface, domain);
                }
                parts[size_t(i)] = part;
                return;
            }
            BRepGProp::SurfaceProperties(face, parts[size_t(i)]);
        } catch (...) {
        }
    };
    OSD_Parallel::For(0, int(faces.size()), one, SINGLE || faces.size() < 4);
    return parts;
}

} // namespace

void solid_quick(const TopoDS_Solid& shape, rust::Slice<double> out) {
    if (out.size() != 4) return;
    std::vector<TopoDS_Face> faces;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) faces.push_back(TopoDS::Face(x.Current()));
    GProp_GProps total;
    for (const GProp_GProps& part : properties(faces, true)) total.Add(part);
    const gp_Pnt c = total.CentreOfMass();
    const double all[4] = {total.Mass(), c.X(), c.Y(), c.Z()};
    std::copy(all, all + 4, out.begin());
}

void faces_quick(const std::vector<TopoDS_Face>& faces, rust::Slice<double> out) {
    if (out.size() != 4 * faces.size()) return;
    const std::vector<GProp_GProps> parts = properties(faces, false);
    for (size_t i = 0; i < parts.size(); ++i) {
        const gp_Pnt c = parts[i].CentreOfMass();
        const double all[4] = {parts[i].Mass(), c.X(), c.Y(), c.Z()};
        std::copy(all, all + 4, out.begin() + 4 * i);
    }
}

} // namespace cadrum
