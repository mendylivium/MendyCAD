// Mendy CAD additions to cadrum: open surfaces, face removal, wrapping.

#include "cadrum/src/surface.h"

#include <BRepAlgoAPI_Defeaturing.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepFill.hxx>
#include <BRepLib.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_Line.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <NCollection_HArray1.hxx>
#include <NCollection_IndexedDataMap.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Shell.hxx>
#include <gp_Ax3.hxx>
#include <gp_Dir2d.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Vec2d.hxx>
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
    for (TopExp_Explorer x(shape, TopAbs_SHELL); x.More(); x.Next()) {
        if (!BRep_Tool::IsClosed(x.Current())) return false;
    }
    return true;
}

// `data`: for each piece of the closed loop its point count, then that many
// (angle, height) pairs. Two points make a straight line.
static std::vector<TopoDS_Edge> loop_on(const opencascade::handle<Geom_Surface>& surface, rust::Slice<const double> data) {
    std::vector<TopoDS_Edge> out;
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
            opencascade::handle<NCollection_HArray1<gp_Pnt2d>> pts = new NCollection_HArray1<gp_Pnt2d>(1, n);
            for (int i = 0; i < n; ++i) pts->SetValue(i + 1, point(i));
            Geom2dAPI_Interpolate fit(pts, false, 1e-9);
            // End tangents from the parabola through three points.
            auto slope = [&](int a, int b, int c) {
                const gp_Pnt2d p = point(a), q = point(b), r = point(c);
                return gp_Vec2d((4 * q.X() - 3 * p.X() - r.X()) / 2, (4 * q.Y() - 3 * p.Y() - r.Y()) / 2);
            };
            const gp_Vec2d first = slope(0, 1, 2), last = slope(n - 1, n - 2, n - 3).Reversed();
            if (first.Magnitude() > 1e-9 && last.Magnitude() > 1e-9) fit.Load(first, last, true);
            fit.Perform();
            if (!fit.IsDone()) throw std::runtime_error("a curve could not be wrapped");
            // Through the raw pointer: GCC 11 rejects the handle upcast here.
            opencascade::handle<Geom2d_Curve> curve = fit.Curve().get();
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

std::unique_ptr<TopoDS_Solid> make_wrapped(double ox, double oy, double oz, double zx, double zy, double zz, double xx, double xy, double xz, double r1, double r2, rust::Slice<const double> data) {
    const gp_Ax3 ax(gp_Pnt(ox, oy, oz), gp_Dir(zx, zy, zz), gp_Dir(xx, xy, xz));
    BRepBuilderAPI_Sewing sewing(1e-4);
    std::vector<TopoDS_Edge> loops[2];
    const double radius[2] = {r1, r2};
    for (int i = 0; i < 2; ++i) {
        opencascade::handle<Geom_Surface> surface = new Geom_CylindricalSurface(ax, radius[i]);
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

} // namespace cadrum
