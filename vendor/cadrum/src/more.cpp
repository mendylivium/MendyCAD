// Mendy CAD additions to cadrum: making and changing surfaces, and flex.

#include "cadrum/src/more.h"
#include "cadrum/src/surface.h"

#include <BOPTools_AlgoTools3D.hxx>
#include <BRepAdaptor_Curve.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GeomAPI_ProjectPointOnSurf.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepAlgoAPI_Splitter.hxx>
#include <BRepOffsetAPI_DraftAngle.hxx>
#include <BRepProj_Projection.hxx>
#include <gp_Pln.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepFill.hxx>
#include <BRepLib.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <Poly_Triangulation.hxx>
#include <BRepOffsetAPI_MakeFilling.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <BRepTools.hxx>
#include <BRepTools_Modification.hxx>
#include <BRepTools_Modifier.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <BSplCLib.hxx>
#include <BSplSLib.hxx>
#include <Bnd_Box.hxx>
#include <Geom2dAPI_Interpolate.hxx>
#include <Geom2d_BSplineCurve.hxx>
#include <Geom2d_Line.hxx>
#include <Geom2d_TrimmedCurve.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <GeomConvert.hxx>
#include <GeomConvert_CompCurveToBSplineCurve.hxx>
#include <GeomFill_Gordon.hxx>
#include <GeomLib.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_Circle.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_Line.hxx>
#include <Geom_Plane.hxx>
#include <Geom_RectangularTrimmedSurface.hxx>
#include <Geom_SurfaceOfLinearExtrusion.hxx>
#include <Geom_SweptSurface.hxx>
#include <Geom_TrimmedCurve.hxx>
#include <IntTools_Context.hxx>
#include <NCollection_Array1.hxx>
#include <NCollection_Array2.hxx>
#include <NCollection_HArray1.hxx>
#include <NCollection_List.hxx>
#include <ShapeFix_Face.hxx>
#include <ShapeFix_Shape.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Shell.hxx>
#include <gp_Ax3.hxx>
#include <gp_Mat.hxx>
#include <gp_Pln.hxx>
#include <gp_Trsf.hxx>
#include <algorithm>
#include <cmath>
#include <functional>
#include <map>
#include <stdexcept>

namespace cadrum {

template <class T> using H = opencascade::handle<T>;
using ShapeList = NCollection_List<TopoDS_Shape>;

std::unique_ptr<std::vector<TopoDS_Wire>> wire_vec_new() { return std::make_unique<std::vector<TopoDS_Wire>>(); }
void wire_vec_push(std::vector<TopoDS_Wire>& v, const TopoDS_Wire& w) { v.push_back(w); }

// See surface.cpp: a real solid when it is closed, else a mere carrier.
static TopoDS_Solid carried(TopoDS_Shell shell) {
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

// Every shell there is, and every face that is in none.
static Bodies collect(const TopoDS_Shape& shape, const char* why) {
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    if (shape.IsNull()) throw std::runtime_error(why);
    for (TopExp_Explorer x(shape, TopAbs_SHELL); x.More(); x.Next()) out->push_back(carried(TopoDS::Shell(x.Current())));
    for (TopExp_Explorer x(shape, TopAbs_FACE, TopAbs_SHELL); x.More(); x.Next()) {
        BRep_Builder builder;
        TopoDS_Shell shell;
        builder.MakeShell(shell);
        builder.Add(shell, x.Current());
        out->push_back(carried(shell));
    }
    if (out->empty()) throw std::runtime_error(why);
    return out;
}

static TopoDS_Shape sewn(const std::vector<TopoDS_Shape>& faces, double tolerance) {
    BRepBuilderAPI_Sewing sewing(tolerance);
    for (const TopoDS_Shape& f : faces) sewing.Add(f);
    sewing.Perform();
    return sewing.SewedShape();
}

static std::vector<TopoDS_Shape> faces_in(const TopoDS_Shape& shape) {
    std::vector<TopoDS_Shape> out;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) out.push_back(x.Current());
    return out;
}

Bodies surf_revolve(const std::vector<TopoDS_Wire>& wires, rust::Slice<const double> axis, double angle) {
    gp_Ax1 ax(gp_Pnt(axis[0], axis[1], axis[2]), gp_Dir(axis[3], axis[4], axis[5]));
    if (angle < 0) ax.Reverse();
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (const TopoDS_Wire& w : wires) {
        BRepPrimAPI_MakeRevol maker(w, ax, std::abs(angle));
        if (!maker.IsDone()) throw std::runtime_error("the profile could not be revolved");
        Bodies made = collect(maker.Shape(), "the profile could not be revolved");
        out->insert(out->end(), made->begin(), made->end());
    }
    return out;
}

Bodies surf_sweep(const std::vector<TopoDS_Wire>& profile, const std::vector<TopoDS_Wire>& spine, double ux, double uy, double uz) {
    if (spine.size() != 1) throw std::runtime_error("the path is not one chain");
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (const TopoDS_Wire& w : profile) {
        BRepOffsetAPI_MakePipeShell maker(spine.front());
        maker.SetMode(gp_Dir(ux, uy, uz));
        maker.SetTransitionMode(BRepBuilderAPI_RightCorner);
        maker.Add(w);
        maker.Build();
        if (!maker.IsDone()) throw std::runtime_error("the profile could not be swept along the path");
        Bodies made = collect(maker.Shape(), "the profile could not be swept along the path");
        out->insert(out->end(), made->begin(), made->end());
    }
    return out;
}

Bodies surf_loft(const std::vector<TopoDS_Wire>& wires, bool ruled) {
    BRepOffsetAPI_ThruSections maker(false, ruled, 1e-6);
    for (const TopoDS_Wire& w : wires) maker.AddWire(w);
    maker.Build();
    if (!maker.IsDone()) throw std::runtime_error("no surface runs through these profiles");
    return collect(maker.Shape(), "no surface runs through these profiles");
}

static H<Geom_Curve> joined(const TopoDS_Wire& wire) {
    GeomConvert_CompCurveToBSplineCurve maker;
    for (TopExp_Explorer x(wire, TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge e = TopoDS::Edge(x.Current());
        double f = 0, l = 0;
        H<Geom_Curve> c = BRep_Tool::Curve(e, f, l);
        if (c.IsNull()) continue;
        H<Geom_BoundedCurve> part = GeomConvert::CurveToBSplineCurve(new Geom_TrimmedCurve(c, f, l)).get();
        if (!maker.Add(part, 1e-5, true, true, 1)) throw std::runtime_error("a curve is not one chain");
    }
    if (maker.BSplineCurve().IsNull()) throw std::runtime_error("a curve is empty");
    return maker.BSplineCurve().get();
}

Bodies surf_network(const std::vector<TopoDS_Wire>& one, const std::vector<TopoDS_Wire>& two) {
    NCollection_Array1<H<Geom_Curve>> a(1, int(one.size())), b(1, int(two.size()));
    for (size_t i = 0; i < one.size(); ++i) a.SetValue(int(i) + 1, joined(one[i]));
    for (size_t i = 0; i < two.size(); ++i) b.SetValue(int(i) + 1, joined(two[i]));
    GeomFill_Gordon maker;
    maker.SetApproximationMode(GeomFill_Gordon::ApproximationMode::AllowApproximateFallback);
    maker.Init(a, b, 1e-4);
    maker.Perform();
    if (!maker.IsDone()) throw std::runtime_error("the curves of both directions must all cross each other");
    BRepBuilderAPI_MakeFace face(maker.Surface(), 1e-6);
    if (!face.IsDone()) throw std::runtime_error("no surface runs through these curves");
    return collect(face.Shape(), "no surface runs through these curves");
}

// Loose edges in order, round each of their loops.
static std::vector<std::vector<TopoDS_Edge>> rounds(const std::vector<TopoDS_Edge>& edges) {
    std::vector<TopoDS_Edge> left(edges);
    std::vector<std::vector<TopoDS_Edge>> out;
    auto end = [](const TopoDS_Edge& e, bool last) {
        BRepAdaptor_Curve c(e);
        return c.Value(last ? c.LastParameter() : c.FirstParameter());
    };
    while (!left.empty()) {
        std::vector<TopoDS_Edge> wire{left.back()};
        const gp_Pnt from = end(left.back(), false);
        gp_Pnt to = end(left.back(), true);
        left.pop_back();
        while (from.Distance(to) > 1e-5) {
            bool found = false;
            for (size_t i = 0; i < left.size() && !found; ++i) {
                for (bool last : {false, true}) {
                    if (end(left[i], last).Distance(to) > 1e-4) continue;
                    to = end(left[i], !last);
                    wire.push_back(left[i]);
                    left.erase(left.begin() + long(i));
                    found = true;
                    break;
                }
            }
            if (!found) throw std::runtime_error("the edges do not form a closed loop");
        }
        out.push_back(wire);
    }
    return out;
}

static std::vector<TopoDS_Wire> loops(const std::vector<TopoDS_Edge>& edges) {
    std::vector<TopoDS_Wire> out;
    for (const std::vector<TopoDS_Edge>& r : rounds(edges)) {
        BRepBuilderAPI_MakeWire wire;
        for (const TopoDS_Edge& e : r) wire.Add(e);
        if (!wire.IsDone()) throw std::runtime_error("the edges do not form a closed loop");
        out.push_back(wire.Wire());
    }
    return out;
}

Bodies surf_planar(const std::vector<TopoDS_Edge>& edges) {
    std::vector<TopoDS_Shape> made;
    for (const TopoDS_Wire& w : loops(edges)) {
        BRepBuilderAPI_MakeFace face(w, true);
        if (!face.IsDone()) throw std::runtime_error("the edges do not lie in one plane");
        made.push_back(face.Shape());
    }
    BRep_Builder builder;
    TopoDS_Compound all;
    builder.MakeCompound(all);
    for (const TopoDS_Shape& f : made) builder.Add(all, f);
    return collect(all, "there are no edges");
}

// The face of `shape` along an edge, and the edge as it lies in it.
static bool face_along(const TopoDS_Shape& shape, const TopoDS_Edge& edge, TopoDS_Face& face, TopoDS_Edge& in) {
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        for (TopExp_Explorer y(x.Current(), TopAbs_EDGE); y.More(); y.Next()) {
            if (y.Current().IsSame(edge)) {
                face = TopoDS::Face(x.Current());
                in = TopoDS::Edge(y.Current());
                return true;
            }
        }
    }
    return false;
}

static Bodies dome(const std::vector<TopoDS_Edge>& rim, const std::vector<TopoDS_Solid>& around, double height);

Bodies surf_fill(const std::vector<TopoDS_Edge>& edges, const std::vector<TopoDS_Solid>& around, bool tangent, double height) {
    // In order round the rim.
    const std::vector<std::vector<TopoDS_Edge>> rim = rounds(edges);
    if (rim.size() != 1) throw std::runtime_error("the edges must form one closed loop");
    BRepOffsetAPI_MakeFilling maker(3, 15, 3, false, 1e-5, 1e-4, 1e-2, 0.1, 8, 12);
    for (const TopoDS_Edge& e : rim.front()) {
        TopoDS_Face face;
        TopoDS_Edge in;
        bool has = false;
        for (const TopoDS_Solid& s : around) {
            if ((has = face_along(s, e, face, in))) break;
        }
        if (has && tangent) maker.Add(e, face, GeomAbs_G1, true);
        else maker.Add(e, GeomAbs_C0, true);
    }
    maker.Build();
    if (!maker.IsDone() && !tangent) throw std::runtime_error("the opening could not be filled");
    if (!maker.IsDone()) return dome(rim.front(), around, height);
    // From faces that stand square to the opening, it rises like a dome.
    if (tangent && maker.G1Error() > 0.2) return dome(rim.front(), around, height);
    return collect(maker.Shape(), "the opening could not be filled");
}

Bodies surf_offset(const std::vector<TopoDS_Face>& faces, double by) {
    std::vector<TopoDS_Shape> all(faces.begin(), faces.end());
    if (std::abs(by) < 1e-9) {
        BRep_Builder builder;
        TopoDS_Compound c;
        builder.MakeCompound(c);
        for (const TopoDS_Shape& f : all) builder.Add(c, f);
        return collect(BRepBuilderAPI_Copy(all.size() == 1 ? TopoDS_Shape(c) : sewn(all, 1e-5)).Shape(), "there are no faces");
    }
    TopoDS_Shape skin = all.size() == 1 ? all.front() : sewn(all, 1e-5);
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    const Bodies parts = collect(skin, "there are no faces");
    for (const TopoDS_Solid& part : *parts) {
        TopExp_Explorer x(part, TopAbs_SHELL);
        TopoDS_Shape made;
        for (GeomAbs_JoinType join : {GeomAbs_Intersection, GeomAbs_Arc}) {
            BRepOffset_MakeOffset maker;
            maker.Initialize(x.Current(), by, 1e-5, BRepOffset_Skin, false, false, join);
            maker.MakeOffsetShape();
            if (!maker.IsDone() || maker.Shape().IsNull() || !BRepCheck_Analyzer(maker.Shape()).IsValid()) continue;
            made = maker.Shape();
            break;
        }
        Bodies one = collect(made, "the faces cannot be offset so far");
        out->insert(out->end(), one->begin(), one->end());
    }
    return out;
}

// Away from a face at its edge, in its plane, and the normal there.
struct Rim {
    gp_Pnt p;
    gp_Vec out, n, along;
};

static Rim rim_at(const TopoDS_Face& face, const TopoDS_Edge& in, const H<Geom2d_Curve>& pc, double t) {
    BRepAdaptor_Surface s(face, false);
    const gp_Pnt2d uv = pc->Value(t);
    Rim r;
    gp_Vec du, dv;
    s.D1(uv.X(), uv.Y(), r.p, du, dv);
    r.n = du.Crossed(dv);
    if (r.n.Magnitude() < 1e-12) throw std::runtime_error("the edge runs through a singular point of its face");
    r.n.Normalize();
    if (face.Orientation() == TopAbs_REVERSED) r.n.Reverse();
    gp_Pnt2d q;
    gp_Vec2d d;
    pc->D1(t, q, d);
    r.along = du * d.X() + dv * d.Y();
    if (in.Orientation() == TopAbs_REVERSED) r.along.Reverse();
    if (r.along.Magnitude() > 1e-12) r.along.Normalize();
    // The face lies to the left of its edge.
    r.out = r.along.Crossed(r.n);
    return r;
}

static H<Geom_Curve> through(const std::vector<gp_Pnt>& pts) {
    bool straight = true;
    const gp_Vec way(pts.front(), pts.back());
    for (size_t i = 0; i < pts.size(); ++i) {
        const gp_Pnt on = pts.front().Translated(way * (double(i) / double(pts.size() - 1)));
        straight = straight && on.Distance(pts[i]) < 1e-8;
    }
    const size_t step = straight ? pts.size() - 1 : 1;
    H<NCollection_HArray1<gp_Pnt>> all = new NCollection_HArray1<gp_Pnt>(1, int((pts.size() - 1) / step + 1));
    for (size_t i = 0; i < pts.size(); i += step) all->SetValue(int(i / step) + 1, pts[i]);
    GeomAPI_Interpolate fit(all, false, 1e-9);
    fit.Perform();
    if (!fit.IsDone()) throw std::runtime_error("a curve could not be made");
    return fit.Curve().get();
}

Bodies surf_ruled(const TopoDS_Solid& shape, const std::vector<TopoDS_Edge>& edges, double length, uint32_t mode, double dx, double dy, double dz) {
    std::vector<TopoDS_Shape> made;
    for (const TopoDS_Edge& e : edges) {
        TopoDS_Face face;
        TopoDS_Edge in;
        if (!face_along(shape, e, face, in)) throw std::runtime_error("an edge has no face");
        double f = 0, l = 0;
        const H<Geom2d_Curve> pc = BRep_Tool::CurveOnSurface(in, face, f, l);
        const int n = 32;
        std::vector<gp_Pnt> a, b;
        for (int i = 0; i <= n; ++i) {
            const Rim r = rim_at(face, in, pc, f + (l - f) * i / n);
            const gp_Vec d = mode == 0 ? r.n : mode == 1 ? r.out : gp_Vec(dx, dy, dz);
            a.push_back(r.p);
            b.push_back(r.p.Translated(d * length));
        }
        double f3 = 0, l3 = 0;
        TopoDS_Edge far;
        if (mode == 2) {
            // The same curve, elsewhere.
            gp_Trsf move;
            move.SetTranslation(gp_Vec(dx, dy, dz) * length);
            far = TopoDS::Edge(BRepBuilderAPI_Copy(in).Shape().Moved(move));
        } else {
            const H<Geom_Curve> c = through(b);
            far = BRepBuilderAPI_MakeEdge(c).Edge();
        }
        (void)f3, (void)l3;
        made.push_back(BRepFill::Face(TopoDS::Edge(in.Oriented(TopAbs_FORWARD)), TopoDS::Edge(far.Oriented(TopAbs_FORWARD))));
    }
    return collect(made.size() == 1 ? made.front() : sewn(made, 1e-4), "no surface could be made");
}

static H<Geom2d_Curve> line2d(const gp_Pnt2d& a, const gp_Pnt2d& b) {
    H<NCollection_HArray1<gp_Pnt2d>> two = new NCollection_HArray1<gp_Pnt2d>(1, 2);
    two->SetValue(1, a);
    two->SetValue(2, b);
    Geom2dAPI_Interpolate fit(two, false, 1e-12);
    fit.Perform();
    if (!fit.IsDone()) throw std::runtime_error("the surface cannot be extended there");
    return fit.Curve().get();
}

Bodies surf_extend(const TopoDS_Solid& shape, const std::vector<TopoDS_Edge>& edges, double length) {
    std::vector<TopoDS_Shape> made = faces_in(shape);
    // Where two of the edges meet, both go to the same corner.
    struct Side {
        TopoDS_Face face;
        TopoDS_Edge in;
        H<Geom2d_Curve> pc;
        double f, l;
        gp_Vec at[2];
    };
    std::vector<Side> sides;
    for (const TopoDS_Edge& e : edges) {
        Side s;
        if (!face_along(shape, e, s.face, s.in)) throw std::runtime_error("an edge has no face");
        s.pc = BRep_Tool::CurveOnSurface(s.in, s.face, s.f, s.l);
        s.at[0] = rim_at(s.face, s.in, s.pc, s.f).out * length;
        s.at[1] = rim_at(s.face, s.in, s.pc, s.l).out * length;
        sides.push_back(s);
    }
    std::vector<Side> before(sides);
    for (size_t i = 0; i < sides.size(); ++i) {
        for (size_t j = 0; j < sides.size(); ++j) {
            if (i == j || !sides[i].face.IsSame(sides[j].face)) continue;
            for (int a = 0; a < 2; ++a) {
                for (int b = 0; b < 2; ++b) {
                    const gp_Pnt p = rim_at(sides[i].face, sides[i].in, sides[i].pc, a ? sides[i].l : sides[i].f).p;
                    const gp_Pnt q = rim_at(sides[j].face, sides[j].in, sides[j].pc, b ? sides[j].l : sides[j].f).p;
                    if (p.Distance(q) > 1e-6) continue;
                    const gp_Vec u = before[i].at[a] / length, v = before[j].at[b] / length;
                    if (1.0 + u.Dot(v) > 0.05) sides[i].at[a] = (u + v) * (length / (1.0 + u.Dot(v)));
                }
            }
        }
    }
    for (const Side& s : sides) {
        TopLoc_Location loc;
        H<Geom_Surface> surface = BRep_Tool::Surface(s.face);
        if (H<Geom_RectangularTrimmedSurface> t = H<Geom_RectangularTrimmedSurface>::DownCast(surface); !t.IsNull()) surface = t->BasisSurface();
        if (H<Geom_BSplineSurface>::DownCast(surface).IsNull() && H<Geom_SurfaceOfLinearExtrusion>::DownCast(surface).IsNull()) {
            // Elementary: it goes on by itself.
        } else {
            double u0, u1, v0, v1;
            BRepTools::UVBounds(s.face, u0, u1, v0, v1);
            H<Geom_BoundedSurface> b;
            if (H<Geom_BSplineSurface> had = H<Geom_BSplineSurface>::DownCast(surface); !had.IsNull()) {
                H<Geom_BSplineSurface> own = H<Geom_BSplineSurface>::DownCast(had->Copy());
                if (own->IsUPeriodic()) own->SetUNotPeriodic();
                if (own->IsVPeriodic()) own->SetVNotPeriodic();
                b = own.get();
            } else {
                H<Geom_Surface> cut = new Geom_RectangularTrimmedSurface(surface, u0, u1, v0, v1);
                b = GeomConvert::SurfaceToBSplineSurface(cut).get();
            }
            const double more = length * 1.5;
            for (bool u : {true, false}) {
                for (bool after : {true, false}) GeomLib::ExtendSurfByLength(b, more, 1, u, after);
            }
            surface = b.get();
        }
        const int n = 32, steps = 12;
        std::vector<gp_Pnt2d> far;
        for (int i = 0; i <= n; ++i) {
            const double w = double(i) / n, t = s.f + (s.l - s.f) * w;
            const Rim r = rim_at(s.face, s.in, s.pc, t);
            // Square to the edge, leaning towards the corners.
            const gp_Vec mix = s.at[0] * (1.0 - w) + s.at[1] * w;
            gp_Vec go = r.out * length + r.along * mix.Dot(r.along);
            gp_Pnt2d uv = s.pc->Value(t);
            for (int k = 0; k < steps; ++k) {
                gp_Pnt p;
                gp_Vec du, dv;
                surface->D1(uv.X(), uv.Y(), p, du, dv);
                const double a = du.Dot(du), b = du.Dot(dv), c = dv.Dot(dv), det = a * c - b * b;
                if (det < 1e-18 * a * c) throw std::runtime_error("the surface cannot be extended there");
                gp_Vec nrm = du.Crossed(dv);
                nrm.Normalize();
                const double m = go.Magnitude();
                go = go - nrm * go.Dot(nrm);
                go = go * (m / std::max(go.Magnitude(), 1e-12));
                const double x = go.Dot(du) / steps, y = go.Dot(dv) / steps;
                uv = gp_Pnt2d(uv.X() + (x * c - y * b) / det, uv.Y() + (y * a - x * b) / det);
            }
            far.push_back(uv);
        }
        bool straight = true;
        for (int i = 0; i <= n; ++i) {
            const double w = double(i) / n;
            const gp_Pnt2d on(far.front().X() * (1 - w) + far.back().X() * w, far.front().Y() * (1 - w) + far.back().Y() * w);
            straight = straight && on.Distance(far[size_t(i)]) < 1e-9 * (1.0 + on.Distance(gp_Pnt2d(0, 0)));
        }
        H<Geom2d_Curve> outer;
        if (straight) outer = line2d(far.front(), far.back());
        else {
            H<NCollection_HArray1<gp_Pnt2d>> pts = new NCollection_HArray1<gp_Pnt2d>(1, n + 1);
            for (int i = 0; i <= n; ++i) pts->SetValue(i + 1, far[size_t(i)]);
            Geom2dAPI_Interpolate fit(pts, false, 1e-12);
            fit.Perform();
            if (!fit.IsDone()) throw std::runtime_error("the surface cannot be extended there");
            outer = fit.Curve().get();
        }
        const gp_Pnt2d a = s.pc->Value(s.f), b = s.pc->Value(s.l);
        H<Geom2d_Curve> near = H<Geom2d_Curve>::DownCast(s.pc->Copy());
        BRepBuilderAPI_MakeWire wire;
        auto add = [&](const H<Geom2d_Curve>& c, double from, double to) {
            TopoDS_Edge e = BRepBuilderAPI_MakeEdge(c, surface, from, to).Edge();
            BRepLib::BuildCurve3d(e, 1e-6);
            wire.Add(e);
        };
        add(near, s.f, s.l);
        const H<Geom2d_Curve> right = line2d(b, far.back()), left = line2d(a, far.front());
        add(right, right->FirstParameter(), right->LastParameter());
        add(outer, outer->FirstParameter(), outer->LastParameter());
        add(left, left->FirstParameter(), left->LastParameter());
        if (!wire.IsDone()) throw std::runtime_error("the surface cannot be extended there");
        BRepBuilderAPI_MakeFace face(surface, wire.Wire(), true);
        if (!face.IsDone()) throw std::runtime_error("the surface cannot be extended there");
        ShapeFix_Face fix(face.Face());
        fix.Perform();
        TopoDS_Face done = TopoDS::Face(fix.Face());
        if (s.face.Orientation() != done.Orientation()) done.Reverse();
        made.push_back(done);
    }
    TopoDS_Shape all = sewn(made, 1e-4);
    ShapeUpgrade_UnifySameDomain unify(all, true, true, false);
    unify.Build();
    return collect(unify.Shape(), "the surface cannot be extended there");
}

Bodies surf_knit(const std::vector<TopoDS_Solid>& shapes, double tolerance) {
    std::vector<TopoDS_Shape> all;
    for (const TopoDS_Solid& s : shapes) {
        for (const TopoDS_Shape& f : faces_in(s)) all.push_back(f);
    }
    return collect(sewn(all, tolerance), "there is nothing to knit");
}

// On which side of the tool a point lies.
class Side {
public:
    explicit Side(const TopoDS_Solid& tool) : tool_(tool) {
        for (TopExp_Explorer x(tool, TopAbs_SHELL); x.More(); x.Next()) closed_ = BRep_Tool::IsClosed(x.Current());
    }
    // Also how far away it is.
    bool front(const gp_Pnt& p, double& far) const {
        const TopoDS_Vertex v = BRepBuilderAPI_MakeVertex(p).Vertex();
        BRepExtrema_DistShapeShape dist(v, faces_only());
        if (!dist.IsDone() || dist.NbSolution() == 0) throw std::runtime_error("the side cannot be told");
        far = dist.Value();
        if (closed_) {
            BRepClass3d_SolidClassifier in(tool_, p, 1e-6);
            return in.State() == TopAbs_OUT;
        }
        // Beside an edge, the face that is looked at most squarely tells.
        double best = -1.0;
        bool front = true;
        for (int i = 1; i <= dist.NbSolution(); ++i) {
            const gp_Pnt q = dist.PointOnShape2(i);
            const TopoDS_Shape s = dist.SupportOnShape2(i);
            for (TopExp_Explorer x(tool_, TopAbs_FACE); x.More(); x.Next()) {
                const TopoDS_Face f = TopoDS::Face(x.Current());
                bool has = f.IsSame(s);
                for (TopExp_Explorer y(f, s.ShapeType()); y.More() && !has; y.Next()) has = y.Current().IsSame(s);
                if (!has) continue;
                BRepAdaptor_Surface a(f, false);
                H<Geom_Surface> g = BRep_Tool::Surface(f);
                GeomAPI_Project on(q, g);
                gp_Pnt at;
                gp_Vec du, dv;
                g->D1(on.u, on.v, at, du, dv);
                gp_Vec n = du.Crossed(dv);
                if (n.Magnitude() < 1e-12) continue;
                n.Normalize();
                if (f.Orientation() == TopAbs_REVERSED) n.Reverse();
                const gp_Vec to(q, p);
                const double c = to.Magnitude() > 1e-12 ? n.Dot(to) / to.Magnitude() : 0.0;
                if (std::abs(c) > best) {
                    best = std::abs(c);
                    front = c > 0;
                }
            }
        }
        return front;
    }

private:
    struct GeomAPI_Project {
        GeomAPI_Project(const gp_Pnt& p, const H<Geom_Surface>& s);
        double u = 0, v = 0;
    };
    TopoDS_Shape faces_only() const {
        BRep_Builder b;
        TopoDS_Compound c;
        b.MakeCompound(c);
        for (TopExp_Explorer x(tool_, TopAbs_FACE); x.More(); x.Next()) b.Add(c, x.Current());
        return c;
    }
    TopoDS_Solid tool_;
    bool closed_ = false;
};

} // namespace cadrum

#include <ShapeAnalysis_Surface.hxx>

namespace cadrum {

Side::GeomAPI_Project::GeomAPI_Project(const gp_Pnt& p, const H<Geom_Surface>& s) {
    ShapeAnalysis_Surface on(s);
    const gp_Pnt2d uv = on.ValueOfUV(p, 1e-6);
    u = uv.X();
    v = uv.Y();
}

static TopoDS_Shape split(const ShapeList& what, const TopoDS_Solid& tool) {
    BRepAlgoAPI_Splitter maker;
#ifndef __wasm__
    maker.SetRunParallel(true);
#endif
    ShapeList tools;
    for (TopExp_Explorer x(tool, TopAbs_FACE); x.More(); x.Next()) tools.Append(x.Current());
    maker.SetArguments(what);
    maker.SetTools(tools);
    maker.SetNonDestructive(true);
    maker.Build();
    if (!maker.IsDone() || maker.Shape().IsNull()) throw std::runtime_error("the tool does not cut it cleanly");
    return maker.Shape();
}

// A place on a face, well away from its rim.
static gp_Pnt place_on(const TopoDS_Face& face) {
    const H<IntTools_Context> ctx = new IntTools_Context;
    gp_Pnt p;
    gp_Pnt2d uv;
    if (BOPTools_AlgoTools3D::PointInFace(face, p, uv, ctx) != 0) throw std::runtime_error("a piece is too small");
    return p;
}

Bodies surf_trim(const TopoDS_Solid& shape, const TopoDS_Solid& tool, bool other) {
    ShapeList what;
    size_t had = 0;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next(), ++had) what.Append(x.Current());
    const TopoDS_Shape made = split(what, tool);
    const Side side(tool);
    std::vector<TopoDS_Shape> keep;
    size_t all = 0;
    for (TopExp_Explorer x(made, TopAbs_FACE); x.More(); x.Next(), ++all) {
        double far = 0;
        if (side.front(place_on(TopoDS::Face(x.Current())), far) != other) keep.push_back(x.Current());
    }
    if (keep.size() == all && all == had) throw std::runtime_error("the tool does not reach the surface");
    if (keep.empty()) throw std::runtime_error("nothing is left on this side");
    return collect(keep.size() == 1 ? keep.front() : sewn(keep, 1e-5), "nothing is left on this side");
}

Bodies surf_cut(const TopoDS_Solid& solid, const TopoDS_Solid& tool, bool other) {
    ShapeList what;
    what.Append(solid);
    const TopoDS_Shape made = split(what, tool);
    const Side side(tool);
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    size_t all = 0;
    for (TopExp_Explorer x(made, TopAbs_SOLID); x.More(); x.Next(), ++all) {
        // The face that is farthest from the tool tells its side.
        double best = -1.0;
        bool front = true;
        for (TopExp_Explorer y(x.Current(), TopAbs_FACE); y.More(); y.Next()) {
            double far = 0;
            const bool f = side.front(place_on(TopoDS::Face(y.Current())), far);
            if (far > best) {
                best = far;
                front = f;
            }
        }
        if (front != other) out->push_back(TopoDS::Solid(x.Current()));
    }
    if (all < 2) throw std::runtime_error("the surface does not pass all the way through the body");
    if (out->empty()) throw std::runtime_error("nothing is left on this side");
    return out;
}

Bodies surf_untrim(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces, bool holes_only) {
    std::vector<TopoDS_Shape> made;
    for (const TopoDS_Shape& s : faces_in(shape)) {
        const TopoDS_Face f = TopoDS::Face(s);
        bool mine = false;
        for (const TopoDS_Face& x : faces) mine = mine || x.IsSame(f);
        if (!mine) {
            made.push_back(f);
            continue;
        }
        H<Geom_Surface> g = BRep_Tool::Surface(f);
        TopoDS_Face done;
        if (holes_only) {
            const TopoDS_Wire outer = BRepTools::OuterWire(TopoDS::Face(f.Oriented(TopAbs_FORWARD)));
            BRep_Builder builder;
            builder.MakeFace(done, g, BRep_Tool::Tolerance(f));
            builder.Add(done, outer);
        } else {
            double u0, u1, v0, v1;
            BRepTools::UVBounds(f, u0, u1, v0, v1);
            if (H<Geom_BSplineSurface> b = H<Geom_BSplineSurface>::DownCast(g); !b.IsNull()) b->Bounds(u0, u1, v0, v1);
            done = BRepBuilderAPI_MakeFace(g, u0, u1, v0, v1, 1e-6).Face();
        }
        done.Orientation(f.Orientation());
        made.push_back(done);
    }
    return collect(made.size() == 1 ? made.front() : sewn(made, 1e-5), "nothing is left");
}

rust::Vec<double> points_on(const TopoDS_Solid& shape) {
    // The plain box is that of the poles, which lie beside a curved face, and
    // the exact one takes long. A fine mesh lies on it.
    rust::Vec<double> out;
    const TopoDS_Shape own = BRepBuilderAPI_Copy(shape, false, false).Shape();
    Bnd_Box box;
    BRepBndLib::Add(own, box, false);
    mesh_all(own, std::max(std::sqrt(box.SquareExtent()) * 5e-4, 1e-6), 0.1, false, true);
    auto take = [&](const gp_Pnt& p) {
        out.push_back(p.X());
        out.push_back(p.Y());
        out.push_back(p.Z());
    };
    for (TopExp_Explorer f(own, TopAbs_FACE); f.More(); f.Next()) {
        TopLoc_Location loc;
        const H<Poly_Triangulation> mesh = BRep_Tool::Triangulation(TopoDS::Face(f.Current()), loc);
        if (mesh.IsNull()) continue;
        for (int i = 1; i <= mesh->NbNodes(); ++i) take(mesh->Node(i).Transformed(loc.Transformation()));
    }
    for (TopExp_Explorer v(own, TopAbs_VERTEX); v.More(); v.Next()) take(BRep_Tool::Pnt(TopoDS::Vertex(v.Current())));
    return out;
}

Bodies surf_prism(const TopoDS_Solid& shape, double dx, double dy, double dz) {
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (const TopoDS_Shape& f : faces_in(shape)) {
        BRepPrimAPI_MakePrism maker(f, gp_Vec(dx, dy, dz));
        for (TopExp_Explorer x(maker.Shape(), TopAbs_SOLID); x.More(); x.Next()) out->push_back(TopoDS::Solid(x.Current()));
    }
    return out;
}

Bodies surf_plane(double ox, double oy, double oz, double nx, double ny, double nz, double size) {
    BRepBuilderAPI_MakeFace face(gp_Pln(gp_Pnt(ox, oy, oz), gp_Dir(nx, ny, nz)), -size, size, -size, size);
    return collect(face.Shape(), "no plane");
}

// ---------------------------------------------------------------------
// Flex
// ---------------------------------------------------------------------

// Where flex takes a point. Local: x is the way it is bent, z along it.
struct Flexing {
    uint32_t kind;
    gp_Pnt o;
    gp_Vec x, y, z;
    double z1, z2, hold, amount;
    // Kind 4: larger or smaller along x, y and z.
    double fx = 1, fy = 1, fz = 1;

    gp_Pnt operator()(const gp_Pnt& p) const {
        const gp_Vec d(o, p);
        const double a = d.Dot(x), b = d.Dot(y), h = d.Dot(z), c = std::min(std::max(h, z1), z2), q = (c - hold) / (z2 - z1);
        double u = a, v = b, w = h;
        if (kind == 4) {
            u = a * fx;
            v = b * fy;
            w = h * fz;
        } else if (kind == 0) {
            const double t = amount * q, r = (z2 - z1) / amount, s = std::sin(t), k = std::cos(t);
            u = r - (r - a) * k + (h - c) * s;
            w = hold + (r - a) * s + (h - c) * k;
        } else if (kind == 1) {
            const double t = amount * q, s = std::sin(t), k = std::cos(t);
            u = a * k - b * s;
            v = a * s + b * k;
        } else if (kind == 2) {
            const double f = 1.0 + amount * q;
            u = a * f;
            v = b * f;
        } else {
            w = h + amount * q;
        }
        return o.Translated(x * u + y * v + z * w);
    }
};

// Knots for interpolating at these parameters, by averaging.
static void flat_knots(const std::vector<double>& t, int degree, NCollection_Array1<double>& k) {
    const int n = int(t.size());
    if (degree == 3) {
        // At the places themselves, but for the second and the last but one:
        // where the curve was not smooth, this one need not be either.
        for (int i = 1; i <= 4; ++i) {
            k(i) = t.front();
            k(n + i) = t.back();
        }
        for (int j = 2; j < n - 2; ++j) k(j + 3) = t[size_t(j)];
        return;
    }
    for (int i = 1; i <= degree + 1; ++i) {
        k(i) = t.front();
        k(n + i) = t.back();
    }
    for (int j = 1; j < n - degree; ++j) {
        double sum = 0;
        for (int i = j; i < j + degree; ++i) sum += t[size_t(i)];
        k(degree + 1 + j) = sum / degree;
    }
}

static void compact(const NCollection_Array1<double>& flat, std::vector<double>& knots, std::vector<int>& mults) {
    for (int i = flat.Lower(); i <= flat.Upper(); ++i) {
        if (!knots.empty() && std::abs(flat(i) - knots.back()) < 1e-14 * std::max(1.0, std::abs(knots.back()))) ++mults.back();
        else {
            knots.push_back(flat(i));
            mults.push_back(1);
        }
    }
}

template <class A, class V> static A array_of(const std::vector<V>& v) {
    A a(1, int(v.size()));
    for (size_t i = 0; i < v.size(); ++i) a.SetValue(int(i) + 1, v[i]);
    return a;
}

// Smooth ones are followed closely, those of many parts part by part.
static int degree_for(const std::vector<double>& breaks) { return breaks.size() > 3 ? 3 : 5; }

static H<Geom_BSplineCurve> curve_through(const std::function<gp_Pnt(double)>& at, const std::vector<double>& t, int DEGREE) {
    const int n = int(t.size());
    NCollection_Array1<double> flat(1, n + DEGREE + 1), par = array_of<NCollection_Array1<double>>(t);
    flat_knots(t, DEGREE, flat);
    NCollection_Array1<int> order(1, n);
    order.Init(0);
    NCollection_Array1<gp_Pnt> poles(1, n);
    for (int i = 1; i <= n; ++i) poles(i) = at(t[size_t(i) - 1]);
    int bad = 0;
    BSplCLib::Interpolate(DEGREE, flat, par, order, poles, bad);
    if (bad != 0) throw std::runtime_error("an edge could not be flexed");
    std::vector<double> k;
    std::vector<int> m;
    compact(flat, k, m);
    return new Geom_BSplineCurve(poles, array_of<NCollection_Array1<double>>(k), array_of<NCollection_Array1<int>>(m), DEGREE);
}

static H<Geom_BSplineSurface> surface_through(const std::function<gp_Pnt(double, double)>& at, const std::vector<double>& us, const std::vector<double>& vs, int DU, int DV) {
    const int nu = int(us.size()), nv = int(vs.size());
    NCollection_Array1<double> fu(1, nu + DU + 1), fv(1, nv + DV + 1);
    flat_knots(us, DU, fu);
    flat_knots(vs, DV, fv);
    NCollection_Array2<gp_Pnt> poles(1, nu, 1, nv);
    for (int i = 1; i <= nu; ++i) {
        for (int j = 1; j <= nv; ++j) poles(i, j) = at(us[size_t(i) - 1], vs[size_t(j) - 1]);
    }
    int bad = 0;
    BSplSLib::Interpolate(DU, DV, fu, fv, array_of<NCollection_Array1<double>>(us), array_of<NCollection_Array1<double>>(vs), poles, bad);
    if (bad != 0) throw std::runtime_error("a face could not be flexed");
    std::vector<double> ku, kv;
    std::vector<int> mu, mv;
    compact(fu, ku, mu);
    compact(fv, kv, mv);
    return new Geom_BSplineSurface(poles, array_of<NCollection_Array1<double>>(ku), array_of<NCollection_Array1<double>>(kv), array_of<NCollection_Array1<int>>(mu), array_of<NCollection_Array1<int>>(mv), DU, DV);
}

// Parts between the knots, each divided alike.
static std::vector<double> stations(const std::vector<double>& breaks, int per) {
    std::vector<double> t;
    for (size_t i = 0; i + 1 < breaks.size(); ++i) {
        for (int k = 0; k < per; ++k) t.push_back(breaks[i] + (breaks[i + 1] - breaks[i]) * k / per);
    }
    t.push_back(breaks.back());
    return t;
}

class FlexChange : public BRepTools_Modification {
public:
    using Map = std::function<gp_Pnt(const gp_Pnt&)>;
    // Which faces and edges the map moves at all: the rest stay as they are.
    using Moves = std::function<bool(const TopoDS_Shape&)>;

    explicit FlexChange(const Map& m, double size) : m_(m), tol_(std::max(size * 1e-6, 2e-6)) {}
    // A map that moves only a region: what lies there is followed at least
    // every `step`, so that a small bump in a large face is not missed.
    // A map that takes straight lines to straight lines: what is round stays
    // round where it can, and splines are followed exactly.
    static H<FlexChange> straight(const Map& m, double size) {
        H<FlexChange> c = new FlexChange(m, size);
        c->straight_ = true;
        return c;
    }
    FlexChange(const Map& m, double size, const Moves& moves, double step, double tol) : m_(m), moves_(moves), step_(step), tol_(std::max(size * 1e-6, tol)) {}

    bool NewSurface(const TopoDS_Face& f, H<Geom_Surface>& s, TopLoc_Location& l, double& tol, bool& rw, bool& rf) override {
        rw = rf = false;
        l = TopLoc_Location();
        const New& n = face(f);
        s = n.surface;
        tol = std::max(BRep_Tool::Tolerance(f), n.off);
        return true;
    }

    bool NewCurve(const TopoDS_Edge& e, H<Geom_Curve>& c, TopLoc_Location& l, double& tol) override {
        l = TopLoc_Location();
        tol = BRep_Tool::Tolerance(e);
        double a = 0, b = 0;
        const H<Geom_Curve> old = BRep_Tool::Curve(e, a, b);
        if (old.IsNull()) return false;
        if (moves_ && !moves_(e)) {
            c = H<Geom_Curve>::DownCast(old->Copy());
            return true;
        }
        if (straight_ && !(c = straight_curve(old, a, b)).IsNull()) return true;
        const auto at = [&](double t) { return m_(old->Value(t)); };
        std::vector<double> breaks{a, b};
        if (H<Geom_BSplineCurve> sp = H<Geom_BSplineCurve>::DownCast(old); !sp.IsNull()) breaks = knots_of(a, b, sp->NbKnots(), [&](int i) { return sp->Knot(i); });
        H<Geom_BSplineCurve> made;
        double off = 0;
        int least = breaks.size() > 8 ? 1 : breaks.size() > 2 ? 4 : 12;
        if (step_ > 0) {
            const double length = GCPnts_AbscissaPoint::Length(BRepAdaptor_Curve(e));
            least = std::max(least, std::min(192, int(std::ceil(length / step_ / double(breaks.size() - 1)))));
        }
        for (int per = least; per <= 192; per *= 2) {
            const std::vector<double> t = stations(breaks, std::max(per, 8 / int(breaks.size() - 1) + 1));
            made = curve_through(at, t, degree_for(breaks));
            off = 0;
            for (size_t i = 0; i + 1 < t.size(); ++i) off = std::max(off, made->Value((t[i] + t[i + 1]) / 2).Distance(at((t[i] + t[i + 1]) / 2)));
            if (off < tol_ || t.size() > 400) break;
        }
        c = made.get();
        tol = std::max(tol, off * 1.5);
        return true;
    }

    bool NewPoint(const TopoDS_Vertex& v, gp_Pnt& p, double& tol) override {
        p = m_(BRep_Tool::Pnt(v));
        tol = std::max(BRep_Tool::Tolerance(v), tol_);
        return true;
    }

    bool NewCurve2d(const TopoDS_Edge& e, const TopoDS_Face& f, const TopoDS_Edge&, const TopoDS_Face&, H<Geom2d_Curve>& c, double& tol) override {
        tol = BRep_Tool::Tolerance(e);
        double a = 0, b = 0;
        H<Geom2d_Curve> old = BRep_Tool::CurveOnSurface(e, f, a, b);
        if (old.IsNull()) return false;
        const New& n = face(f);
        if (!n.flat && n.along == 1) {
            c = H<Geom2d_Curve>::DownCast(old->Copy());
            return true;
        }
        // In the new plane, or farther along the axis.
        const H<Geom_Surface> was = BRep_Tool::Surface(f);
        const gp_Pln plane = n.flat ? H<Geom_Plane>::DownCast(n.surface)->Pln() : gp_Pln();
        const auto at = [&](double t) {
            const gp_Pnt2d uv = old->Value(t);
            if (!n.flat) return gp_Pnt(uv.X(), uv.Y() * n.along, 0);
            const gp_Pnt q = m_(was->Value(uv.X(), uv.Y()));
            const gp_Vec d(plane.Location(), q);
            return gp_Pnt(d.Dot(gp_Vec(plane.XAxis().Direction())), d.Dot(gp_Vec(plane.YAxis().Direction())), 0);
        };
        H<Geom2d_Curve> base = old;
        if (H<Geom2d_TrimmedCurve> t = H<Geom2d_TrimmedCurve>::DownCast(base); !t.IsNull()) base = t->BasisCurve();
        if (straight_ && !H<Geom2d_Line>::DownCast(base).IsNull()) {
            const gp_Pnt p = at(a), q = at(b);
            NCollection_Array1<gp_Pnt2d> ends(1, 2);
            ends(1) = gp_Pnt2d(p.X(), p.Y());
            ends(2) = gp_Pnt2d(q.X(), q.Y());
            c = new Geom2d_BSplineCurve(ends, array_of<NCollection_Array1<double>>(std::vector<double>{a, b}), array_of<NCollection_Array1<int>>(std::vector<int>{2, 2}), 1);
            return true;
        }
        std::vector<double> breaks{a, b};
        if (H<Geom2d_BSplineCurve> sp = H<Geom2d_BSplineCurve>::DownCast(old); !sp.IsNull()) breaks = knots_of(a, b, sp->NbKnots(), [&](int i) { return sp->Knot(i); });
        H<Geom_BSplineCurve> made;
        double off = 0;
        for (int per = breaks.size() > 8 ? 1 : breaks.size() > 2 ? 4 : 12; per <= 192; per *= 2) {
            const std::vector<double> t = stations(breaks, std::max(per, 8 / int(breaks.size() - 1) + 1));
            made = curve_through(at, t, degree_for(breaks));
            off = 0;
            for (size_t i = 0; i + 1 < t.size(); ++i) off = std::max(off, made->Value((t[i] + t[i + 1]) / 2).Distance(at((t[i] + t[i + 1]) / 2)));
            if (off < tol_ || t.size() > 400) break;
        }
        NCollection_Array1<gp_Pnt2d> poles(1, made->NbPoles());
        for (int i = 1; i <= made->NbPoles(); ++i) poles(i) = gp_Pnt2d(made->Pole(i).X(), made->Pole(i).Y());
        std::vector<double> k;
        std::vector<int> m;
        for (int i = 1; i <= made->NbKnots(); ++i) {
            k.push_back(made->Knot(i));
            m.push_back(made->Multiplicity(i));
        }
        c = new Geom2d_BSplineCurve(poles, array_of<NCollection_Array1<double>>(k), array_of<NCollection_Array1<int>>(m), made->Degree());
        tol = std::max(tol, off * 1.5);
        return true;
    }

    bool NewParameter(const TopoDS_Vertex&, const TopoDS_Edge&, double&, double&) override { return false; }

    GeomAbs_Shape Continuity(const TopoDS_Edge& e, const TopoDS_Face& f1, const TopoDS_Face& f2, const TopoDS_Edge&, const TopoDS_Face&, const TopoDS_Face&) override {
        return std::min(BRep_Tool::Continuity(e, f1, f2), GeomAbs_C1);
    }

private:
    struct New {
        H<Geom_Surface> surface;
        bool flat = false;
        double off = 0;
        // Round it an axis: how much farther its points lie along it.
        double along = 1;
    };

    // Where directions go, when the map takes straight lines to straight lines.
    gp_Vec sent(const gp_Dir& v) const { return gp_Vec(m_(gp_Pnt(0, 0, 0)), m_(gp_Pnt(v.XYZ()))); }

    // Does a circle about z stay a circle? How much larger, and its new axes.
    bool round(const gp_Ax3& ax, double& wider, double& longer, gp_Ax3& to) const {
        const gp_Vec x = sent(ax.XDirection()), y = sent(ax.YDirection()), z = sent(ax.Direction());
        wider = x.Magnitude();
        longer = z.Magnitude();
        if (wider < 1e-9 || longer < 1e-9 || std::abs(wider - y.Magnitude()) > 1e-9 * wider) return false;
        if (std::abs(x.Dot(y)) > 1e-9 * wider * wider || std::abs(x.Dot(z)) + std::abs(y.Dot(z)) > 1e-9 * wider * longer) return false;
        to = gp_Ax3(m_(ax.Location()), gp_Dir(z), gp_Dir(x));
        if (to.YDirection().XYZ().Dot(y.XYZ()) < 0) to.YReverse();
        return true;
    }

    // The same kind of curve with the same parameters, if there is one.
    H<Geom_Curve> straight_curve(H<Geom_Curve> c, double a, double b) const {
        if (H<Geom_TrimmedCurve> t = H<Geom_TrimmedCurve>::DownCast(c); !t.IsNull()) c = t->BasisCurve();
        if (!H<Geom_Line>::DownCast(c).IsNull()) {
            NCollection_Array1<gp_Pnt> ends(1, 2);
            ends(1) = m_(c->Value(a));
            ends(2) = m_(c->Value(b));
            return new Geom_BSplineCurve(ends, array_of<NCollection_Array1<double>>(std::vector<double>{a, b}), array_of<NCollection_Array1<int>>(std::vector<int>{2, 2}), 1);
        }
        if (H<Geom_Circle> k = H<Geom_Circle>::DownCast(c); !k.IsNull()) {
            // Only its own plane matters.
            const gp_Ax2 ax = k->Position();
            const gp_Vec x = sent(ax.XDirection()), y = sent(ax.YDirection());
            const double r = x.Magnitude();
            if (std::abs(r - y.Magnitude()) > 1e-9 * r || std::abs(x.Dot(y)) > 1e-9 * r * r) return {};
            return new Geom_Circle(gp_Ax2(m_(ax.Location()), gp_Dir(x.Crossed(y)), gp_Dir(x)), k->Radius() * r);
        }
        if (H<Geom_BSplineCurve> s = H<Geom_BSplineCurve>::DownCast(c); !s.IsNull()) {
            H<Geom_BSplineCurve> n = H<Geom_BSplineCurve>::DownCast(s->Copy());
            for (int i = 1; i <= n->NbPoles(); ++i) n->SetPole(i, m_(n->Pole(i)));
            return n;
        }
        return {};
    }

    void straight_surface(H<Geom_Surface> s, New& n) const {
        if (H<Geom_RectangularTrimmedSurface> t = H<Geom_RectangularTrimmedSurface>::DownCast(s); !t.IsNull()) s = t->BasisSurface();
        double wider = 1, longer = 1;
        gp_Ax3 to;
        if (H<Geom_CylindricalSurface> c = H<Geom_CylindricalSurface>::DownCast(s); !c.IsNull()) {
            if (!round(c->Position(), wider, longer, to)) return;
            n.surface = new Geom_CylindricalSurface(to, c->Radius() * wider);
            n.along = longer;
        } else if (H<Geom_ConicalSurface> c = H<Geom_ConicalSurface>::DownCast(s); !c.IsNull()) {
            if (!round(c->Position(), wider, longer, to)) return;
            const double out = std::sin(c->SemiAngle()) * wider, up = std::cos(c->SemiAngle()) * longer;
            n.surface = new Geom_ConicalSurface(to, std::atan2(out, up), c->RefRadius() * wider);
            n.along = std::hypot(out, up);
        } else if (H<Geom_BSplineSurface> b = H<Geom_BSplineSurface>::DownCast(s); !b.IsNull()) {
            b = H<Geom_BSplineSurface>::DownCast(b->Copy());
            for (int i = 1; i <= b->NbUPoles(); ++i) {
                for (int j = 1; j <= b->NbVPoles(); ++j) b->SetPole(i, j, m_(b->Pole(i, j)));
            }
            n.surface = b;
        }
    }

    template <class F> static std::vector<double> knots_of(double a, double b, int n, F knot) {
        std::vector<double> out{a};
        for (int i = 1; i <= n; ++i) {
            const double k = knot(i);
            if (k > out.back() + (b - a) * 1e-6 && k < b - (b - a) * 1e-6) out.push_back(k);
        }
        out.push_back(b);
        return out;
    }

    const New& face(const TopoDS_Face& f) {
        const auto key = std::make_pair(f.TShape().get(), f.Location().HashCode());
        auto found = made_.find(key);
        if (found != made_.end()) return found->second;
        const H<Geom_Surface> was = BRep_Tool::Surface(f);
        double u0, u1, v0, v1;
        BRepTools::UVBounds(f, u0, u1, v0, v1);
        const auto at = [&](double u, double v) { return m_(was->Value(u, v)); };
        New n;
        const bool moved = moves_ && moves_(f);
        if (moves_ && !moved) {
            n.surface = was;
            return made_.emplace(key, n).first->second;
        }
        // Does it only move as a whole?
        gp_Pnt p, q;
        gp_Vec du, dv;
        const double um = (u0 + u1) / 2, vm = (v0 + v1) / 2;
        was->D1(um, vm, p, du, dv);
        std::vector<gp_Pnt> from, to;
        // On the rim, which lies on one face of the trim planes or the other.
        for (int i = 0; i <= 12; ++i) {
            for (int j = 0; j <= 12; ++j) {
                const double u = u0 + (u1 - u0) * i / 12, v = v0 + (v1 - v0) * j / 12;
                from.push_back(was->Value(u, v));
                to.push_back(at(u, v));
            }
        }
        // Three places far apart, before and after.
        size_t a = 0, b = 0, c = 0;
        for (size_t i = 0; i < from.size(); ++i) if (from[i].Distance(from[a]) * to[i].Distance(to[a]) > from[b].Distance(from[a]) * to[b].Distance(to[a])) b = i;
        double tall = 0;
        for (size_t i = 0; i < from.size(); ++i) {
            const double h = gp_Vec(from[a], from[b]).Crossed(gp_Vec(from[a], from[i])).Magnitude() * gp_Vec(to[a], to[b]).Crossed(gp_Vec(to[a], to[i])).Magnitude();
            if (h > tall) {
                tall = h;
                c = i;
            }
        }
        const gp_Vec ab(from[a], from[b]), ac(from[a], from[c]), AB(to[a], to[b]), AC(to[a], to[c]);
        // What a region map reaches is followed point by point.
        bool rigid = !moved && tall > 1e-18 && AB.Crossed(AC).Magnitude() > 1e-10;
        bool flat = rigid;
        if (rigid) {
            gp_Trsf move;
            move.SetDisplacement(gp_Ax3(from[a], gp_Dir(ab.Crossed(ac)), gp_Dir(ab)), gp_Ax3(to[a], gp_Dir(AB.Crossed(AC)), gp_Dir(AB)));
            const gp_Pln plane(gp_Ax3(to[a], gp_Dir(AB.Crossed(AC)), gp_Dir(AB)));
            for (size_t i = 0; i < from.size(); ++i) {
                rigid = rigid && from[i].Transformed(move).Distance(to[i]) < 1e-7;
                flat = flat && plane.Distance(to[i]) < 1e-7;
            }
            if (rigid) n.surface = H<Geom_Surface>::DownCast(was->Transformed(move));
            else if (flat && BRepAdaptor_Surface(f, false).GetType() == GeomAbs_Plane) {
                // Its front stays its front.
                gp_Pnt x;
                gp_Vec s, t;
                was->D1(um, vm, x, s, t);
                const double e = std::max(u1 - u0, v1 - v0) * 1e-4;
                const gp_Vec S(at(um, vm), at(um + e, vm)), T(at(um, vm), at(um, vm + e));
                gp_Ax3 ax(to[a], gp_Dir(S.Crossed(T)), gp_Dir(AB));
                n.surface = new Geom_Plane(ax);
                n.flat = true;
            }
        }
        if (straight_ && n.surface.IsNull()) straight_surface(was, n);
        if (n.surface.IsNull()) {
            std::vector<double> bu{u0, u1}, bv{v0, v1};
            if (H<Geom_BSplineSurface> sp = H<Geom_BSplineSurface>::DownCast(was); !sp.IsNull()) {
                bu = knots_of(u0, u1, sp->NbUKnots(), [&](int i) { return sp->UKnot(i); });
                bv = knots_of(v0, v1, sp->NbVKnots(), [&](int i) { return sp->VKnot(i); });
            }
            // What is extruded or revolved has the parts of its profile.
            if (H<Geom_SweptSurface> swept = H<Geom_SweptSurface>::DownCast(was); !swept.IsNull()) {
                H<Geom_Curve> c = swept->BasisCurve();
                if (H<Geom_TrimmedCurve> t = H<Geom_TrimmedCurve>::DownCast(c); !t.IsNull()) c = t->BasisCurve();
                if (H<Geom_BSplineCurve> sp = H<Geom_BSplineCurve>::DownCast(c); !sp.IsNull()) {
                    const bool along_u = !H<Geom_SurfaceOfLinearExtrusion>::DownCast(was).IsNull();
                    (along_u ? bu : bv) = knots_of(along_u ? u0 : v0, along_u ? u1 : v1, sp->NbKnots(), [&](int i) { return sp->Knot(i); });
                }
            }
            // Not more than it takes: what is flexed may be flexed again.
            int pu = bu.size() > 8 ? 1 : bu.size() > 4 ? 2 : 8, pv = bv.size() > 8 ? 1 : bv.size() > 4 ? 2 : 8;
            if (step_ > 0) {
                BRepAdaptor_Surface ad(f, false);
                const double ru = ad.UResolution(step_), rv = ad.VResolution(step_);
                if (ru > 0) pu = std::max(pu, std::min(128, int(std::ceil((u1 - u0) / ru / double(bu.size() - 1)))));
                if (rv > 0) pv = std::max(pv, std::min(128, int(std::ceil((v1 - v0) / rv / double(bv.size() - 1)))));
            }
            for (;;) {
                const std::vector<double> us = stations(bu, pu), vs = stations(bv, pv);
                const H<Geom_BSplineSurface> s = surface_through(at, us, vs, degree_for(bu), degree_for(bv));
                double du_off = 0, dv_off = 0;
                for (size_t i = 0; i + 1 < us.size(); ++i) {
                    for (size_t j = 0; j + 1 < vs.size(); ++j) {
                        const double u = (us[i] + us[i + 1]) / 2, v = (vs[j] + vs[j + 1]) / 2;
                        du_off = std::max(du_off, s->Value(u, vs[j]).Distance(at(u, vs[j])));
                        dv_off = std::max(dv_off, s->Value(us[i], v).Distance(at(us[i], v)));
                    }
                }
                n.surface = s.get();
                n.off = du_off + dv_off;
                const bool more_u = du_off > tol_ && us.size() < 130, more_v = dv_off > tol_ && vs.size() < 130;
                if (!more_u && !more_v) break;
                if (more_u) pu *= 2;
                if (more_v) pv *= 2;
            }
        }
        return made_.emplace(key, n).first->second;
    }

    Map m_;
    Moves moves_;
    double step_ = 0;
    bool straight_ = false;
    double tol_;
    std::map<std::pair<const void*, size_t>, New> made_;
};

// Up from a rim, as its faces stand there, and over to the middle: the quarter
// of an ellipse from every point.
static Bodies dome(const std::vector<TopoDS_Edge>& rim, const std::vector<TopoDS_Solid>& around, double height) {
    struct Part {
        TopoDS_Face face;
        TopoDS_Edge in;
        H<Geom2d_Curve> pc;
        double f, l;
        std::vector<double> breaks;
    };
    std::vector<Part> parts;
    gp_XYZ middle(0, 0, 0), up(0, 0, 0);
    int count = 0;
    for (const TopoDS_Edge& e : rim) {
        Part p;
        bool has = false;
        for (const TopoDS_Solid& s : around) {
            if ((has = face_along(s, e, p.face, p.in))) break;
        }
        if (!has) throw std::runtime_error("a smooth patch needs edges of faces");
        p.pc = BRep_Tool::CurveOnSurface(p.in, p.face, p.f, p.l);
        p.breaks = {p.f, p.l};
        double f = 0, l = 0;
        const H<Geom_Curve> c = BRep_Tool::Curve(p.in, f, l);
        if (H<Geom_BSplineCurve> sp = H<Geom_BSplineCurve>::DownCast(c); !sp.IsNull()) {
            p.breaks = {p.f};
            for (int i = 1; i <= sp->NbKnots(); ++i) {
                const double k = sp->Knot(i);
                if (k > p.breaks.back() + (p.l - p.f) * 1e-6 && k < p.l - (p.l - p.f) * 1e-6) p.breaks.push_back(k);
            }
            p.breaks.push_back(p.l);
        }
        for (int i = 0; i < 32; ++i, ++count) {
            const Rim r = rim_at(p.face, p.in, p.pc, p.f + (p.l - p.f) * (i + 0.5) / 32);
            middle += r.p.XYZ();
            up += r.out.XYZ();
        }
        parts.push_back(p);
    }
    middle /= count;
    if (up.Modulus() < count * 0.1) throw std::runtime_error("the faces around do not stand up together");
    up.Normalize();
    double reach = 0;
    for (const Part& p : parts) {
        for (int i = 0; i < 32; ++i) reach += gp_Pnt(middle).Distance(rim_at(p.face, p.in, p.pc, p.f + (p.l - p.f) * (i + 0.5) / 32).p) / count;
    }
    const double h = height > 1e-6 ? height : reach;
    std::vector<TopoDS_Shape> made;
    for (const Part& p : parts) {
        const auto at = [&](double t, double q) {
            const Rim r = rim_at(p.face, p.in, p.pc, t);
            const double s = std::sin(q * M_PI / 2), c = std::cos(q * M_PI / 2);
            const gp_XYZ dir = r.out.XYZ() * (1 - s * s) + up * (s * s);
            return gp_Pnt(middle + (r.p.XYZ() - middle) * c + dir * (h * s));
        };
        const std::vector<double> us = stations(p.breaks, std::max(2, 24 / int(p.breaks.size() - 1))), vs = stations({0.0, 1.0}, 16);
        const H<Geom_BSplineSurface> s = surface_through(at, us, vs, degree_for(p.breaks), 5);
        BRepBuilderAPI_MakeFace face(s, 1e-5);
        if (!face.IsDone()) throw std::runtime_error("the opening could not be filled");
        TopoDS_Face done = face.Face();
        // Its front is outside.
        gp_Pnt o;
        gp_Vec a, b;
        s->D1((p.f + p.l) / 2, 0.5, o, a, b);
        if (a.Crossed(b).Dot(gp_Vec(gp_Pnt(middle), o)) < 0) done.Reverse();
        made.push_back(done);
    }
    return collect(made.size() == 1 ? made.front() : sewn(made, 1e-4), "the opening could not be filled");
}

Bodies surf_pieces(const TopoDS_Solid& shape, const std::vector<TopoDS_Solid>& tools) {
    BRepAlgoAPI_Splitter maker;
#ifndef __wasm__
    maker.SetRunParallel(true);
#endif
    ShapeList what, with;
    what.Append(shape);
    for (const TopoDS_Solid& t : tools) {
        for (TopExp_Explorer x(t, TopAbs_FACE); x.More(); x.Next()) with.Append(x.Current());
    }
    maker.SetArguments(what);
    maker.SetTools(with);
    maker.SetNonDestructive(true);
    maker.Build();
    if (!maker.IsDone()) throw std::runtime_error("the outline does not cut it cleanly");
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(maker.Shape(), TopAbs_SOLID); x.More(); x.Next()) out->push_back(TopoDS::Solid(x.Current()));
    return out;
}

// Only the surface of one face changes, and not at its rim.
class FreeChange : public BRepTools_Modification {
public:
    FreeChange(const TopoDS_Face& f, H<Geom_Surface> s, double off) : face_(f), surface_(s), off_(off) {}
    bool NewSurface(const TopoDS_Face& f, H<Geom_Surface>& s, TopLoc_Location& l, double& tol, bool& rw, bool& rf) override {
        rw = rf = false;
        if (!f.IsSame(face_)) return false;
        s = surface_;
        l = TopLoc_Location();
        tol = std::max(BRep_Tool::Tolerance(f), off_);
        return true;
    }
    bool NewCurve(const TopoDS_Edge& e, H<Geom_Curve>& c, TopLoc_Location& l, double& tol) override {
        double a = 0, b = 0;
        const H<Geom_Curve> old = BRep_Tool::Curve(e, l, a, b);
        if (old.IsNull()) return false;
        c = H<Geom_Curve>::DownCast(old->Copy());
        tol = std::max(BRep_Tool::Tolerance(e), off_);
        return true;
    }
    bool NewPoint(const TopoDS_Vertex& v, gp_Pnt& p, double& tol) override {
        p = BRep_Tool::Pnt(v);
        tol = std::max(BRep_Tool::Tolerance(v), off_);
        return true;
    }
    bool NewCurve2d(const TopoDS_Edge& e, const TopoDS_Face& f, const TopoDS_Edge&, const TopoDS_Face&, H<Geom2d_Curve>& c, double& tol) override {
        double a = 0, b = 0;
        const H<Geom2d_Curve> old = BRep_Tool::CurveOnSurface(e, f, a, b);
        if (old.IsNull()) return false;
        c = H<Geom2d_Curve>::DownCast(old->Copy());
        tol = std::max(BRep_Tool::Tolerance(e), off_);
        return true;
    }
    bool NewParameter(const TopoDS_Vertex&, const TopoDS_Edge&, double&, double&) override { return false; }
    GeomAbs_Shape Continuity(const TopoDS_Edge& e, const TopoDS_Face& a, const TopoDS_Face& b, const TopoDS_Edge&, const TopoDS_Face&, const TopoDS_Face&) override { return std::min(BRep_Tool::Continuity(e, a, b), GeomAbs_C1); }

private:
    TopoDS_Face face_;
    H<Geom_Surface> surface_;
    double off_;
};

Bodies freeform(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& picked, rust::Slice<const double> bumps) {
    if (picked.size() != 1) throw std::runtime_error("select one face");
    const TopoDS_Face face = picked.front();
    const H<Geom_Surface> was = BRep_Tool::Surface(face);
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    struct Bump {
        gp_Pnt c;
        gp_Vec by;
        double r;
    };
    std::vector<Bump> all;
    BRep_Builder builder;
    TopoDS_Compound rim;
    builder.MakeCompound(rim);
    for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
        const TopoDS_Edge e = TopoDS::Edge(x.Current());
        if (!BRep_Tool::Degenerated(e) && !BRep_Tool::IsClosed(e, face)) builder.Add(rim, e);
    }
    for (size_t i = 0; i + 6 < bumps.size(); i += 7) {
        Bump b;
        gp_Vec du, dv;
        double u = u0 + (u1 - u0) * bumps[i], v = v0 + (v1 - v0) * bumps[i + 1];
        // Clicked on the face: where on it.
        if (!std::isnan(bumps[i + 4])) {
            GeomAPI_ProjectPointOnSurf on(gp_Pnt(bumps[i + 4], bumps[i + 5], bumps[i + 6]), was, u0, u1, v0, v1, 1e-7);
            if (on.NbPoints() < 1) throw std::runtime_error("a point is not on the face");
            on.LowerDistanceParameters(u, v);
        }
        was->D1(u, v, b.c, du, dv);
        b.by = du.Crossed(dv);
        if (b.by.Magnitude() < 1e-12) throw std::runtime_error("a point lies where the face is singular");
        b.by.Normalize();
        if (face.Orientation() == TopAbs_REVERSED) b.by.Reverse();
        b.by *= bumps[i + 2];
        BRepExtrema_DistShapeShape dist(BRepBuilderAPI_MakeVertex(b.c).Vertex(), rim);
        const double far = dist.IsDone() && dist.NbSolution() > 0 ? dist.Value() : 1e9;
        b.r = bumps[i + 3] > 1e-9 ? std::min(bumps[i + 3], far) : far;
        if (b.r < 1e-4) throw std::runtime_error("a point lies on the rim of the face");
        if (b.r > 1e8) throw std::runtime_error("enter how widely the face is pushed");
        BRepBuilderAPI_MakeVertex at(b.c);
        BRepExtrema_DistShapeShape on(at.Vertex(), face);
        if (on.IsDone() && on.Value() > 1e-5) throw std::runtime_error("a point lies in a hole of the face, or beside it");
        all.push_back(b);
    }
    const auto at = [&](double u, double v) {
        const gp_Pnt p = was->Value(u, v);
        gp_Pnt q = p;
        for (const Bump& b : all) {
            const double s = p.SquareDistance(b.c) / (b.r * b.r);
            if (s < 1) q.Translate(b.by * ((1 - s) * (1 - s) * (1 - s)));
        }
        return q;
    };
    double least = 1e300;
    for (const Bump& b : all) least = std::min(least, b.r);
    BRepAdaptor_Surface a(face, false);
    const double ru = a.UResolution(1.0), rv = a.VResolution(1.0);
    int nu = std::min(160, std::max(24, int((u1 - u0) / ru / least * 8))), nv = std::min(160, std::max(24, int((v1 - v0) / rv / least * 8)));
    H<Geom_BSplineSurface> s;
    double off = 0;
    for (int tries = 0; tries < 2; ++tries) {
        const std::vector<double> us = stations({u0, u1}, nu), vs = stations({v0, v1}, nv);
        s = surface_through(at, us, vs, 3, 3);
        off = 0;
        for (size_t i = 0; i + 1 < us.size(); ++i) {
            for (size_t j = 0; j + 1 < vs.size(); ++j) {
                const double u = (us[i] + us[i + 1]) / 2, v = (vs[j] + vs[j + 1]) / 2;
                off = std::max(off, s->Value(u, v).Distance(at(u, v)));
            }
        }
        if (off < 1e-4) break;
        nu = std::min(160, nu * 2);
        nv = std::min(160, nv * 2);
    }
    const H<BRepTools_Modification> change = new FreeChange(face, s.get(), off);
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(shape, TopAbs_SHELL); x.More(); x.Next()) {
        BRepTools_Modifier mod(x.Current(), change);
        if (!mod.IsDone()) throw std::runtime_error("the face could not be deformed");
        TopoDS_Shape made = mod.ModifiedShape(x.Current());
        BRepLib::SameParameter(made, 1e-6, true);
        BRepLib::UpdateTolerances(made);
        TopoDS_Shell shell = TopoDS::Shell(made);
        shell.Closed(BRep_Tool::IsClosed(shell));
        out->push_back(carried(shell));
    }
    return out;
}

Bodies flex(const TopoDS_Solid& shape, uint32_t kind, rust::Slice<const double> n) {
    Flexing m;
    m.kind = kind;
    m.o = gp_Pnt(n[0], n[1], n[2]);
    m.x = gp_Vec(n[3], n[4], n[5]);
    m.z = gp_Vec(n[6], n[7], n[8]);
    m.y = m.z.Crossed(m.x);
    m.z1 = n[9];
    m.z2 = n[10];
    m.hold = n[11];
    m.amount = n[12];
    if (kind == 4) {
        m.fx = n[9];
        m.fy = n[10];
        m.fz = n[11];
    }
    Bnd_Box box;
    BRepBndLib::Add(shape, box, false);
    const double size = std::sqrt(box.SquareExtent());
    double lo = 1e300, hi = -1e300;
    double x0, y0, z0, x1, y1, z1;
    box.Get(x0, y0, z0, x1, y1, z1);
    for (int i = 0; i < 8; ++i) {
        const double h = gp_Vec(m.o, gp_Pnt(i & 1 ? x1 : x0, i & 2 ? y1 : y0, i & 4 ? z1 : z0)).Dot(m.z);
        lo = std::min(lo, h);
        hi = std::max(hi, h);
    }
    // Faces and edges end where it begins and ends.
    std::vector<TopoDS_Shape> faces = faces_in(shape);
    ShapeList what, tools;
    for (const TopoDS_Shape& f : faces) what.Append(f);
    for (int side = 0; side < 2; ++side) {
        const double h = side == 0 ? m.z1 : m.z2;
        if (n[size_t(13 + side)] == 0.0 || h <= lo + 1e-6 || h >= hi - 1e-6) continue;
        tools.Append(BRepBuilderAPI_MakeFace(gp_Pln(m.o.Translated(m.z * h), gp_Dir(m.z)), -size * 4, size * 4, -size * 4, size * 4).Face());
    }
    if (!tools.IsEmpty()) {
        BRepAlgoAPI_Splitter maker;
#ifndef __wasm__
    maker.SetRunParallel(true);
#endif
        maker.SetArguments(what);
        maker.SetTools(tools);
        maker.SetNonDestructive(true);
        maker.Build();
        if (!maker.IsDone()) throw std::runtime_error("the body cannot be divided at the trim planes");
        faces = faces_in(maker.Shape());
    }
    const TopoDS_Shape skin = tools.IsEmpty() ? TopoDS_Shape(shape) : sewn(faces, 1e-5);
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(skin, TopAbs_SHELL); x.More(); x.Next()) {
        const TopoDS_Shape own = BRepBuilderAPI_Copy(x.Current(), true, false).Shape();
        const H<BRepTools_Modification> change = kind == 4 ? H<BRepTools_Modification>(FlexChange::straight(m, size)) : H<BRepTools_Modification>(new FlexChange(m, size));
        BRepTools_Modifier mod(own, change);
        if (!mod.IsDone()) throw std::runtime_error("the body could not be flexed");
        TopoDS_Shape made = mod.ModifiedShape(own);
        BRepLib::SameParameter(made, 1e-6, true);
        BRepLib::UpdateTolerances(made);
        TopoDS_Shell shell = TopoDS::Shell(made);
        shell.Closed(BRep_Tool::IsClosed(shell));
        TopoDS_Solid body = carried(shell);
        if (!BRepCheck_Analyzer(body).IsValid()) {
            ShapeFix_Shape fix(body);
            fix.Perform();
            for (TopExp_Explorer y(fix.Shape(), TopAbs_SOLID); y.More(); y.Next()) body = TopoDS::Solid(y.Current());
        }
        out->push_back(body);
    }
    if (out->empty()) throw std::runtime_error("the body could not be flexed");
    return out;
}

// ---------------------------------------------------------------------
// Deform
// ---------------------------------------------------------------------

// How much of a push is left at `s` of the radius (0 at the middle, 1 at the
// rim), smooth at both: the higher `k`, the more pointed.
static double falloff(double s, double k) {
    if (s >= 1) return 0;
    return std::pow(1 - s * s, k);
}

Bodies deform(const TopoDS_Solid& shape, uint32_t kind, rust::Slice<const double> n) {
    Bnd_Box box;
    BRepBndLib::Add(shape, box, false);
    const double size = std::sqrt(box.SquareExtent());
    FlexChange::Map map;
    Bnd_Box reach;
    double radius = 0;
    if (kind == 0) {
        // n: the point, the push (a vector), the radius, the stiffness power.
        if (n.size() < 8) throw std::runtime_error("too few numbers");
        const gp_Pnt c(n[0], n[1], n[2]);
        const gp_Vec v(n[3], n[4], n[5]);
        radius = n[6];
        const double k = n[7];
        if (radius <= 1e-9) throw std::runtime_error("enter a radius");
        map = [=](const gp_Pnt& p) { return p.Translated(v * falloff(p.Distance(c) / radius, k)); };
        reach.Add(c);
    } else if (kind == 1) {
        // n: the radius, the stiffness power, the spacing of the samples, then
        // pairs of samples: where a curve is, and where it goes.
        if (n.size() < 3) throw std::runtime_error("too few numbers");
        radius = n[0];
        const double k = n[1], spacing = n[2];
        if (radius <= 1e-9) throw std::runtime_error("enter a radius");
        std::vector<gp_Pnt> from;
        std::vector<gp_Vec> by;
        for (size_t i = 3; i + 5 < n.size(); i += 6) {
            from.emplace_back(n[i], n[i + 1], n[i + 2]);
            by.emplace_back(n[i + 3] - n[i], n[i + 4] - n[i + 1], n[i + 5] - n[i + 2]);
            reach.Add(from.back());
        }
        if (from.empty()) throw std::runtime_error("select the curves");
        const double s2 = std::max(spacing * spacing * 4, 1e-12);
        map = [=](const gp_Pnt& p) {
            double least = 1e300;
            for (const gp_Pnt& a : from) least = std::min(least, p.SquareDistance(a));
            if (least >= radius * radius) return p;
            // Nearby samples count most: a smooth average of their moves.
            gp_Vec sum(0, 0, 0);
            double weight = 0;
            for (size_t i = 0; i < from.size(); ++i) {
                const double w = std::exp(-(p.SquareDistance(from[i]) - least) / s2);
                if (w < 1e-12) continue;
                sum += by[i] * w;
                weight += w;
            }
            return p.Translated(sum * (falloff(std::sqrt(least) / radius, k) / weight));
        };
    } else {
        throw std::runtime_error("unknown kind of deform");
    }
    reach.Enlarge(radius);
    // What lies within the radius: for a point, exactly; for curves, by box.
    const bool point = kind == 0;
    const gp_Pnt middle(n[0], n[1], n[2]);
    const FlexChange::Moves moves = [reach, point, middle, radius](const TopoDS_Shape& s) {
        Bnd_Box b;
        BRepBndLib::Add(s, b, false);
        if (b.IsOut(reach)) return false;
        if (!point) return true;
        BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(middle).Vertex(), s);
        return !d.IsDone() || d.NbSolution() < 1 || d.Value() < radius;
    };
    const double step = radius / 6;
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(shape, TopAbs_SHELL); x.More(); x.Next()) {
        const TopoDS_Shape own = BRepBuilderAPI_Copy(x.Current(), true, false).Shape();
        // Followed to two micrometres: closer only took longer.
        const H<BRepTools_Modification> change = new FlexChange(map, size, moves, step, 2e-3);
        BRepTools_Modifier mod(own, change);
        if (!mod.IsDone()) throw std::runtime_error("the body could not be deformed");
        TopoDS_Shape made = mod.ModifiedShape(own);
        BRepLib::SameParameter(made, 1e-6, true);
        BRepLib::UpdateTolerances(made);
        TopoDS_Shell shell = TopoDS::Shell(made);
        shell.Closed(BRep_Tool::IsClosed(shell));
        TopoDS_Solid body = carried(shell);
        if (!BRepCheck_Analyzer(body).IsValid()) {
            ShapeFix_Shape fix(body);
            fix.Perform();
            for (TopExp_Explorer y(fix.Shape(), TopAbs_SOLID); y.More(); y.Next()) body = TopoDS::Solid(y.Current());
        }
        out->push_back(body);
    }
    if (out->empty()) throw std::runtime_error("the body could not be deformed");
    return out;
}

bool solid_valid(const TopoDS_Solid& shape) {
    return guarded_or<bool>(false, [&]() -> bool {
    // Mendy CAD: a triangulation kept for display that an operation left
    // stale is not a fault of the body.
    if (!shape.IsNull()) drop_stale(shape);
    // Mendy CAD: on every core (a body of lettering took ~100 ms on one).
#ifdef __wasm__
    return !shape.IsNull() && BRepCheck_Analyzer(shape).IsValid();
#else
    return !shape.IsNull() && BRepCheck_Analyzer(shape, true, true).IsValid();
#endif
    });
}

Bodies solid_fixed(const TopoDS_Solid& shape) {
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    ShapeFix_Shape fix(shape);
    fix.Perform();
    for (TopExp_Explorer x(fix.Shape(), TopAbs_SOLID); x.More(); x.Next()) {
        TopoDS_Solid s = TopoDS::Solid(x.Current());
        if (BRepCheck_Analyzer(s).IsValid()) out->push_back(s);
    }
    return out;
}

} // namespace cadrum

namespace cadrum {

// Mendy CAD: Draft. The faces turn by the angle about where they meet the
// neutral plane, away from the direction of pull.
Bodies draft_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces, rust::Slice<const double> n) {
    if (n.size() < 10) throw std::runtime_error("draft: ten numbers are needed");
    if (faces.empty()) throw std::runtime_error("no face to draft");
    const gp_Dir pull(n[0], n[1], n[2]);
    const gp_Pln neutral(gp_Pnt(n[3], n[4], n[5]), gp_Dir(n[6], n[7], n[8]));
    BRepOffsetAPI_DraftAngle maker(shape);
    for (const TopoDS_Face& f : faces) {
        maker.Add(f, pull, n[9], neutral);
        if (!maker.AddDone()) throw std::runtime_error("a face cannot be drafted about this neutral plane (it may be parallel to it, or too steep)");
    }
    maker.Build();
    if (!maker.IsDone() || maker.Shape().IsNull()) throw std::runtime_error("the draft could not be made");
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(maker.Shape(), TopAbs_SOLID); x.More(); x.Next()) out->push_back(TopoDS::Solid(x.Current()));
    if (out->empty()) throw std::runtime_error("the draft left no solid");
    return out;
}

// Mendy CAD: Split Line. The faces are divided where the tool (a surface)
// crosses them; the solid stays one, with more faces.
Bodies split_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces, const TopoDS_Solid& tool) {
    BRep_Builder b;
    TopoDS_Compound picked;
    b.MakeCompound(picked);
    if (faces.empty()) {
        for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) b.Add(picked, x.Current());
    } else {
        for (const TopoDS_Face& f : faces) b.Add(picked, f);
    }
    BRepAlgoAPI_Section section(picked, tool, false);
    section.ComputePCurveOn1(true);
    section.Approximation(true);
    section.Build();
    if (!section.IsDone()) throw std::runtime_error("the line could not be found on the faces");
    ShapeList tools;
    for (TopExp_Explorer x(section.Shape(), TopAbs_EDGE); x.More(); x.Next()) tools.Append(x.Current());
    if (tools.IsEmpty()) throw std::runtime_error("the sketch does not cross the faces");
    BRepAlgoAPI_Splitter maker;
    ShapeList args;
    args.Append(shape);
    maker.SetArguments(args);
    maker.SetTools(tools);
    maker.Build();
    if (!maker.IsDone() || maker.Shape().IsNull()) throw std::runtime_error("the faces could not be split");
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer x(maker.Shape(), TopAbs_SOLID); x.More(); x.Next()) out->push_back(TopoDS::Solid(x.Current()));
    if (out->empty()) throw std::runtime_error("the split left no solid");
    return out;
}

} // namespace cadrum

namespace cadrum {

// Mendy CAD: Move Face (Offset). The faces move along their normals by `by`,
// the faces around them stretching or shrinking to meet them.
Bodies offset_faces(const TopoDS_Solid& shape, const std::vector<TopoDS_Face>& faces, double by) {
    if (faces.empty()) throw std::runtime_error("no face to move");
    // Only faces running on until they meet: arcs would round the moved
    // edges, which Move Face does not do, and building those arcs between
    // faces moved by unlike amounts can bring the whole program down.
    for (GeomAbs_JoinType join : {GeomAbs_Intersection}) {
        BRepOffset_MakeOffset maker;
        maker.Initialize(shape, 0.0, 1e-6, BRepOffset_Skin, true, false, join);
        for (const TopoDS_Face& f : faces) maker.SetOffsetOnFace(f, by);
        maker.MakeOffsetShape();
        if (!maker.IsDone() || maker.Shape().IsNull()) continue;
        auto out = std::make_unique<std::vector<TopoDS_Solid>>();
        for (TopExp_Explorer x(maker.Shape(), TopAbs_SOLID); x.More(); x.Next()) out->push_back(TopoDS::Solid(x.Current()));
        if (out->empty()) {
            for (TopExp_Explorer x(maker.Shape(), TopAbs_SHELL); x.More(); x.Next()) {
                BRepBuilderAPI_MakeSolid solid(TopoDS::Shell(x.Current()));
                if (!solid.IsDone()) continue;
                TopoDS_Solid s = solid.Solid();
                BRepLib::OrientClosedSolid(s);
                out->push_back(s);
            }
        }
        bool sound = !out->empty();
        for (const TopoDS_Solid& s : *out) sound = sound && BRepCheck_Analyzer(s).IsValid();
        if (sound) return out;
    }
    throw std::runtime_error("the faces around cannot follow the moved faces");
}

} // namespace cadrum

namespace cadrum {

// Mendy CAD: Projected Curve. The edges, carried along `dir` (both ways),
// where they meet the faces.
std::unique_ptr<std::vector<TopoDS_Edge>> project_edges(const std::vector<TopoDS_Edge>& edges, const std::vector<TopoDS_Face>& faces, double dx, double dy, double dz) {
    if (faces.empty()) throw std::runtime_error("no face to project onto");
    BRep_Builder b;
    TopoDS_Compound onto;
    b.MakeCompound(onto);
    for (const TopoDS_Face& f : faces) b.Add(onto, f);
    auto out = std::make_unique<std::vector<TopoDS_Edge>>();
    const gp_Dir dir(dx, dy, dz);
    for (const TopoDS_Edge& e : edges) {
        BRepProj_Projection proj(e, onto, dir);
        if (!proj.IsDone()) continue;
        for (TopExp_Explorer x(proj.Shape(), TopAbs_EDGE); x.More(); x.Next()) out->push_back(TopoDS::Edge(x.Current()));
    }
    if (out->empty()) throw std::runtime_error("the sketch, carried along its normal, does not meet the faces");
    return out;
}

} // namespace cadrum

namespace cadrum {

// Mendy CAD: Clearance Verification. The shortest distance between two
// bodies, and the two points where it is (six numbers into `pts`).
double normal_near(const TopoDS_Solid& shape, rust::Slice<const double> at, rust::Slice<double> out) {
    if (at.size() < 3 || out.size() < 3) throw std::runtime_error("too few numbers");
    const gp_Pnt p(at[0], at[1], at[2]);
    BRepExtrema_DistShapeShape d(BRepBuilderAPI_MakeVertex(p).Vertex(), shape);
    d.Perform();
    if (!d.IsDone() || d.NbSolution() < 1) throw std::runtime_error("the body is not found there");
    // A point on an edge or a vertex: the faces around it, averaged.
    gp_Vec sum(0, 0, 0);
    const auto add = [&](const TopoDS_Face& f, double u, double v) {
        BRepAdaptor_Surface s(f);
        gp_Pnt q;
        gp_Vec du, dv;
        s.D1(u, v, q, du, dv);
        gp_Vec n = du.Crossed(dv);
        if (n.Magnitude() < 1e-12) return;
        n.Normalize();
        if (f.Orientation() == TopAbs_REVERSED) n.Reverse();
        sum += n;
    };
    for (int i = 1; i <= d.NbSolution(); ++i) {
        if (d.SupportTypeShape2(i) == BRepExtrema_IsInFace) {
            double u = 0, v = 0;
            d.ParOnFaceS2(i, u, v);
            add(TopoDS::Face(d.SupportOnShape2(i)), u, v);
        }
    }
    if (sum.Magnitude() < 1e-12) {
        const gp_Pnt q = d.PointOnShape2(1);
        // Every face the place touches, on its rim too.
        for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
            const TopoDS_Face f = TopoDS::Face(x.Current());
            BRepExtrema_DistShapeShape on(BRepBuilderAPI_MakeVertex(q).Vertex(), f);
            if (!on.IsDone() || on.NbSolution() < 1 || on.Value() > 1e-5) continue;
            GeomAPI_ProjectPointOnSurf onto(q, BRep_Tool::Surface(f));
            if (onto.NbPoints() < 1) continue;
            double u = 0, v = 0;
            onto.LowerDistanceParameters(u, v);
            add(f, u, v);
        }
    }
    if (sum.Magnitude() < 1e-12) throw std::runtime_error("there is no face there");
    sum.Normalize();
    out[0] = sum.X();
    out[1] = sum.Y();
    out[2] = sum.Z();
    return d.Value();
}

double solid_distance(const TopoDS_Solid& a, const TopoDS_Solid& b, rust::Slice<double> pts) {
    BRepExtrema_DistShapeShape d(a, b);
    d.Perform();
    if (!d.IsDone() || d.NbSolution() < 1) throw std::runtime_error("the distance cannot be found");
    const gp_Pnt p = d.PointOnShape1(1), q = d.PointOnShape2(1);
    if (pts.size() >= 6) {
        pts[0] = p.X(); pts[1] = p.Y(); pts[2] = p.Z();
        pts[3] = q.X(); pts[4] = q.Y(); pts[5] = q.Z();
    }
    return d.Value();
}

} // namespace cadrum
