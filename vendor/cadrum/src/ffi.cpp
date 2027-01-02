#include "cadrum/src/ffi.rs.h"

// ==================== OCCT headers (impl only — not exposed via wrapper.h) ====================
//
// Grouped by responsibility. Anything used in wrapper.h is included there;
// here we only pull in what the implementations need.

// --- Standard / exceptions ---
#include <Standard_Failure.hxx>
#include <stdexcept>

// --- Topology types & navigation ---
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopAbs_ShapeEnum.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <NCollection_IndexedMap.hxx>
#include <NCollection_List.hxx>
#include <TopTools_ShapeMapHasher.hxx>

// --- Geometry primitives (gp / Geom / 2d) ---
#include <gp_Ax1.hxx>
#include <gp_Ax2.hxx>
#include <gp_Ax3.hxx>
#include <gp_Circ.hxx>
#include <gp_Cone.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Pln.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <gp_Trsf.hxx>
#include <Geom_CylindricalSurface.hxx>
#include <Geom_Plane.hxx>
#include <Geom_ConicalSurface.hxx>
#include <Geom_SphericalSurface.hxx>
#include <Geom_ToroidalSurface.hxx>
#include <Geom2d_Line.hxx>
#include <GC_MakeArcOfCircle.hxx>

// --- BRep builders (faces / wires / edges / solid primitives) ---
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <BRepTopAdaptor_FClass2d.hxx>
#include <BRepLib.hxx>
#include <BRepLib_ToolTriangulatedShape.hxx>
#include <BRepBuilderAPI_Copy.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepCheck_Edge.hxx>
#include <BRep_TEdge.hxx>
#include <BRep_CurveRepresentation.hxx>
#include <TopTools_IndexedDataMapOfShapeListOfShape.hxx>
#include <ShapeFix_Edge.hxx>
#include <gp_Pnt2d.hxx>
#include <gp_Dir2d.hxx>
#include <ShapeFix_Face.hxx>
#include <BRepBuilderAPI_MakePolygon.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeVertex.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepExtrema_ExtPF.hxx>
#include <BRepLProp_SLProps.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeCone.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <BRepPrimAPI_MakeHalfSpace.hxx>
#include <BRepPrimAPI_MakeSphere.hxx>
#include <BRepPrimAPI_MakePrism.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <BRepPrimAPI_MakeTorus.hxx>

// --- Boolean operations & shape cleanup ---
#include <BOPAlgo_CellsBuilder.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <BRepTools_History.hxx>

// --- Sweep / pipe / loft ---
#include <BRepFilletAPI_MakeFillet.hxx>
#include <BRepFilletAPI_MakeChamfer.hxx>
#include <BRepOffsetAPI_MakeOffsetShape.hxx>
#include <BRepOffsetAPI_MakePipeShell.hxx>
#include <BRepOffsetAPI_MakeThickSolid.hxx>
#include <BRepOffsetAPI_ThruSections.hxx>
#include <BRepOffset_MakeOffset.hxx>
#include <BRepOffset_Mode.hxx>
#include <GeomAbs_JoinType.hxx>
#include <GeomAbs_SurfaceType.hxx>

// --- Mesh, classification, mass / surface properties ---
#include <BRepMesh_IncrementalMesh.hxx>
#include <IMeshTools_Parameters.hxx>
#include <Poly_TriangulationParameters.hxx>
#include <BRepMesh_Context.hxx>
#include <BRepMesh_DefaultRangeSplitter.hxx>
#include <BRepMesh_DelaunayBaseMeshAlgo.hxx>
#include <BRepMesh_DelaunayNodeInsertionMeshAlgo.hxx>
#include <BRepMesh_FaceDiscret.hxx>
#include <BRepMesh_MeshAlgoFactory.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <GeomAbs_SurfaceType.hxx>
#include <BRepTools.hxx>
#include <Poly_Triangulation.hxx>
#include <BRepBndLib.hxx>
#include <Bnd_Box.hxx>
#include <BRepGProp.hxx>
#include <GProp_GProps.hxx>

// --- Curve adaptation / approximation ---
#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_CompCurve.hxx>
#include <GCPnts_TangentialDeflection.hxx>
#include <GCPnts_AbscissaPoint.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <Extrema_ExtPC.hxx>
#include <Geom_BSplineCurve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <NCollection_Array2.hxx>
#include <NCollection_HArray1.hxx>
#include <Precision.hxx>

// --- I/O (BREP / STEP / progress) ---
#include <BinTools.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <Message_ProgressRange.hxx>
#include <Message.hxx>

// --- C++ standard library ---
#include <istream>
#include <ostream>
#include <sstream>
#include <streambuf>
#include <cmath>
#include <cstring>
#include <cstdint>
#include <algorithm>
#include <unordered_map>
#include <unordered_set>
#include <array>

namespace cadrum {

// OCCT defaults to a stdout printer that emits "Statistics on Transfer" banners on STEP read/write.
// Clear all printers at load time per the documented recommendation.
// ******        Statistics on Transfer (Write)                 ******
static const int _silence_occt_default_printer = []() {
    Message::DefaultMessenger()->ChangePrinters().Clear();
    return 0;
}();

// ==================== Solid <-> TopoDS_Shape narrowing ====================

// Narrow to the SOLID the bridge promises; a container yields its first solid.
static std::unique_ptr<TopoDS_Solid> to_solid(const TopoDS_Shape& shape) {
    if (!shape.IsNull() && shape.ShapeType() == TopAbs_SOLID) return std::make_unique<TopoDS_Solid>(TopoDS::Solid(shape));
    if (!shape.IsNull()) {
        TopExp_Explorer ex(shape, TopAbs_SOLID);
        if (ex.More()) return std::make_unique<TopoDS_Solid>(TopoDS::Solid(ex.Current()));
    }
    throw std::runtime_error("result contains no solid");
}

// The solid under `shape`, or its one closed shell upgraded to a positively oriented
// solid. Face handles are kept, so face history computed on `shape` stays valid.
static std::unique_ptr<TopoDS_Solid> solid_from_shell(const TopoDS_Shape& shape) {
    if (TopExp_Explorer(shape, TopAbs_SOLID).More()) return to_solid(shape);
    TopExp_Explorer ex(shape, TopAbs_SHELL);
    if (!ex.More()) throw std::runtime_error("result contains no shell");
    TopoDS_Shell shell = TopoDS::Shell(ex.Current());
    ex.Next();
    if (ex.More()) throw std::runtime_error("result contains more than one shell");
    if (!BRep_Tool::IsClosed(shell)) throw std::runtime_error("the shell is not closed");
    shell.Closed(true);
    BRepBuilderAPI_MakeSolid solid_maker(shell);
    if (!solid_maker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeSolid did not complete");
    TopoDS_Solid solid = solid_maker.Solid();
    BRepLib::OrientClosedSolid(solid);
    return std::make_unique<TopoDS_Solid>(solid);
}

// Every SOLID under `shape` as shallow handle copies; anything else is dropped.
static std::unique_ptr<std::vector<TopoDS_Solid>> solids_of(const TopoDS_Shape& shape) {
    auto out = std::make_unique<std::vector<TopoDS_Solid>>();
    for (TopExp_Explorer ex(shape, TopAbs_SOLID); ex.More(); ex.Next()) {
        out->push_back(TopoDS::Solid(ex.Current()));
    }
    return out;
}

// The compound OCCT's writers and mesher take in place of a list of solids.
static TopoDS_Compound compound_of(const std::vector<TopoDS_Solid>& solids) {
    BRep_Builder builder;
    TopoDS_Compound compound;
    builder.MakeCompound(compound);
    for (const auto& s : solids) builder.Add(compound, s);
    return compound;
}

// ==================== Shape Constructors ====================

std::unique_ptr<TopoDS_Solid> make_half_space(
    double ox, double oy, double oz,
    double nx, double ny, double nz)
{
    gp_Pnt origin(ox, oy, oz);
    gp_Dir normal(nx, ny, nz);
    gp_Pln plane(origin, normal);

    BRepBuilderAPI_MakeFace face_maker(plane);
    TopoDS_Face face = face_maker.Face();

    // Reference point is on the SAME side as the normal.
    // BRepPrimAPI_MakeHalfSpace fills the ref_point side,
    // so the solid occupies the half-space where the normal points.
    double len = std::sqrt(nx*nx + ny*ny + nz*nz);
    gp_Pnt ref_point(ox + nx/len, oy + ny/len, oz + nz/len);

    BRepPrimAPI_MakeHalfSpace maker(face, ref_point);
    return std::make_unique<TopoDS_Solid>(maker.Solid());
}

static Handle(Geom_Surface) surface_of(uint32_t kind, double ox, double oy, double oz, double zx, double zy, double zz, double xx, double xy, double xz, double p1, double p2);

std::unique_ptr<TopoDS_Face> make_face(
    uint32_t kind,
    double ox, double oy, double oz,
    double zx, double zy, double zz,
    double xx, double xy, double xz,
    double p1, double p2,
    const std::vector<TopoDS_Wire>& wires)
{
    Handle(Geom_Surface) surface = surface_of(kind, ox, oy, oz, zx, zy, zz, xx, xy, xz, p1, p2);
    if (!wires.empty() && !BRep_Tool::IsClosed(wires.back())) throw std::runtime_error("trailing edges do not close a loop");
    if (wires.empty()) {
        // Only a sphere or torus closes on itself without a boundary.
        if (kind != 4 && kind != 5) throw std::runtime_error("empty profile on an unbounded surface");
        return std::make_unique<TopoDS_Face>(BRepBuilderAPI_MakeFace(surface, Precision::Confusion()).Face());
    }
    BRep_Builder builder;
    TopoDS_Face bare;
    builder.MakeFace(bare, surface, Precision::Confusion());
    for (const TopoDS_Wire& w : wires) builder.Add(bare, w);
    ShapeFix_Edge edge_fixer;
    for (TopExp_Explorer x(bare, TopAbs_EDGE); x.More(); x.Next()) edge_fixer.FixAddPCurve(TopoDS::Edge(x.Current()), bare, false);
    if (kind == 3) {
        // A single ring round a cone closes at the apex, which ShapeFix does not
        // add as it does a sphere's pole: give it a degenerate edge there.
        int rings = 0;
        for (const TopoDS_Wire& w : wires) {
            double du = 0;
            for (TopExp_Explorer x(w, TopAbs_EDGE); x.More(); x.Next()) {
                double f, l;
                Handle(Geom2d_Curve) c = BRep_Tool::CurveOnSurface(TopoDS::Edge(x.Current()), bare, f, l);
                du += c->Value(l).X() - c->Value(f).X();
            }
            if (std::abs(std::abs(du) - 2 * M_PI) < 0.1) ++rings;
        }
        if (rings == 1) {
            Handle(Geom_ConicalSurface) cone = Handle(Geom_ConicalSurface)::DownCast(surface);
            TopoDS_Edge apex;
            builder.MakeEdge(apex);
            builder.Degenerated(apex, true);
            builder.UpdateEdge(apex, new Geom2d_Line(gp_Pnt2d(0, -cone->RefRadius() / std::sin(cone->SemiAngle())), gp_Dir2d(1, 0)), bare, Precision::Confusion());
            builder.Range(apex, bare, 0, 2 * M_PI);
            TopoDS_Vertex v;
            builder.MakeVertex(v, cone->Apex(), Precision::Confusion());
            builder.Add(apex, v.Oriented(TopAbs_FORWARD));
            builder.Add(apex, v.Oriented(TopAbs_REVERSED));
            TopoDS_Wire w;
            builder.MakeWire(w);
            builder.Add(w, apex);
            builder.Add(bare, w);
        }
    }
    // A loop round a periodic direction needs a seam, and Perform alters the
    // wires so that FixMissingSeam no longer recognises them; seam first.
    ShapeFix_Face fixer(bare);
    fixer.FixMissingSeam();
    // As in STEP, the face lies left of each loop seen from the surface normal.
    fixer.FixOrientationMode() = 0;
    fixer.Perform();
    TopoDS_Shape fixed = fixer.Result();
    if (fixed.IsNull() || fixed.ShapeType() != TopAbs_FACE) throw std::runtime_error("loops bound no single region");
    const TopoDS_Face& face = TopoDS::Face(fixed);
    GProp_GProps props;
    BRepGProp::SurfaceProperties(face, props);
    if (!(props.Mass() > 0) || !BRepCheck_Analyzer(face).IsValid()) throw std::runtime_error("loops bound no finite region: wind each loop counterclockwise about the surface normal round the face, so holes run clockwise");
    // The fix widens an edge's tolerance to cover its distance from the surface.
    if (BRep_Tool::MaxTolerance(face, TopAbs_EDGE) > 1.0e-4) throw std::runtime_error("profile does not lie on the surface");
    return std::make_unique<TopoDS_Face>(face);
}

// Same placement and kind codes as face_surface, so a face round-trips through it.
static Handle(Geom_Surface) surface_of(
    uint32_t kind,
    double ox, double oy, double oz,
    double zx, double zy, double zz,
    double xx, double xy, double xz,
    double p1, double p2)
{
    // OCCT only rejects negative radii; a zero one gives a face with no area.
    const bool has_radius = kind != 1 && kind != 3;
    if (has_radius && !(p1 > Precision::Confusion())) throw std::runtime_error("radius must be positive");
    if (kind == 5 && !(p2 > Precision::Confusion())) throw std::runtime_error("minor radius must be positive");
    const gp_Ax3 pos(gp_Pnt(ox, oy, oz), gp_Dir(zx, zy, zz), gp_Dir(xx, xy, xz));
    switch (kind) {
        case 1: return new Geom_Plane(pos);
        case 2: return new Geom_CylindricalSurface(pos, p1);
        case 3: return new Geom_ConicalSurface(pos, p2, p1);
        case 4: return new Geom_SphericalSurface(pos, p1);
        case 5: return new Geom_ToroidalSurface(pos, p1, p2);
        default: throw std::runtime_error("unknown surface kind");
    }
}

std::unique_ptr<TopoDS_Solid> make_box(
    double x1, double y1, double z1,
    double x2, double y2, double z2)
{
    double minx = std::min(x1, x2);
    double miny = std::min(y1, y2);
    double minz = std::min(z1, z2);
    double maxx = std::max(x1, x2);
    double maxy = std::max(y1, y2);
    double maxz = std::max(z1, z2);

    gp_Pnt p_min(minx, miny, minz);
    double dx = maxx - minx;
    double dy = maxy - miny;
    double dz = maxz - minz;

    BRepPrimAPI_MakeBox maker(p_min, dx, dy, dz);
    return std::make_unique<TopoDS_Solid>(maker.Solid());
}

std::unique_ptr<TopoDS_Solid> make_cylinder(
    double px, double py, double pz,
    double dx, double dy, double dz,
    double radius, double height)
{
    gp_Pnt center(px, py, pz);
    gp_Dir direction(dx, dy, dz);
    gp_Ax2 axis(center, direction);

    BRepPrimAPI_MakeCylinder maker(axis, radius, height);
    return std::make_unique<TopoDS_Solid>(maker.Solid());
}

std::unique_ptr<TopoDS_Solid> make_sphere(
    double cx, double cy, double cz,
    double radius)
{
    gp_Pnt center(cx, cy, cz);
    BRepPrimAPI_MakeSphere maker(center, radius);
    return std::make_unique<TopoDS_Solid>(maker.Solid());
}

std::unique_ptr<TopoDS_Solid> make_cone(
    double px, double py, double pz,
    double dx, double dy, double dz,
    double r1, double r2, double height)
{
    gp_Pnt center(px, py, pz);
    gp_Dir direction(dx, dy, dz);
    gp_Ax2 axis(center, direction);
    BRepPrimAPI_MakeCone maker(axis, r1, r2, height);
    return std::make_unique<TopoDS_Solid>(maker.Solid());
}

std::unique_ptr<TopoDS_Solid> make_torus(
    double px, double py, double pz,
    double dx, double dy, double dz,
    double r1, double r2)
{
    gp_Pnt center(px, py, pz);
    gp_Dir direction(dx, dy, dz);
    gp_Ax2 axis(center, direction);
    BRepPrimAPI_MakeTorus maker(axis, r1, r2);
    return std::make_unique<TopoDS_Solid>(maker.Solid());
}

std::unique_ptr<TopoDS_Solid> deep_copy(const TopoDS_Solid& shape) {
    // Mendy CAD: with the display triangulation (a copy is made before a
    // fillet, and the faces it leaves need not be meshed again).
    BRepBuilderAPI_Copy copier(shape, true, true);
    return to_solid(copier.Shape());
}

// ==================== STEP read post-processing ====================

// Recover Solids from a STEP-read Compound that has disjoint shells / loose
// faces (multi-color export from SolveSpace etc.). Returns the original
// compound if no orphan faces are found (= valid STEP, zero overhead).
//
// If `colorMap` is non-null, remaps its keys for faces whose TShape* changed
// during sewing (only applicable when called from the color path).
//
// See #129 for the reproducer and root-cause analysis.
//
// Design notes:
//   - has_orphans を残す理由: SewedShape().IsNull() でも判定可能だが、
//     (a) 空入力 Perform() を回避、(b) 「sewing 不要」と「sewing 失敗」を区別、
//     の 2 点で明示フラグ優位。
//   - Solid 配下の face を sewer に入れない理由: 既存 valid Solid の face は
//     TShape* preserve したい (colormap キー保持 + 既存挙動互換)。
//   - TopoDS_Iterator (immediate children) ではなく TopExp_Explorer (再帰) を
//     使う理由: STEP のツリー構造で valid Solid が深い所に埋まり、その兄弟に
//     orphan face がある混在ケース (例: Compound { sub { Solid + face×6 } })
//     を救うため。
//   - tolerance = Precision::Confusion(): 重複 EDGE_CURVE は座標完全一致なので
//     最厳設定で十分。緩めると意図しない縫合リスクが増す。
static TopoDS_Shape try_sew_orphan_faces(
    const TopoDS_Shape& compound,
    std::unordered_map<uint64_t, std::array<float, 3>>* colorMap)
{
    // 1. 既存 Solid と配下 face TShape* 集合を回収
    std::unordered_set<const TopoDS_TShape*> in_solid;
    std::vector<TopoDS_Shape> existing_solids;
    for (TopExp_Explorer sx(compound, TopAbs_SOLID); sx.More(); sx.Next()) {
        existing_solids.push_back(sx.Current());
        for (TopExp_Explorer fx(sx.Current(), TopAbs_FACE); fx.More(); fx.Next()) {
            in_solid.insert(fx.Current().TShape().get());
        }
    }

    // 2. 孤立 face を Sewing に投入
    BRepBuilderAPI_Sewing sewer(Precision::Confusion());
    bool has_orphans = false;
    std::vector<TopoDS_Shape> orphan_faces;  // color remap 用に保持
    for (TopExp_Explorer fx(compound, TopAbs_FACE); fx.More(); fx.Next()) {
        if (in_solid.count(fx.Current().TShape().get()) == 0) {
            sewer.Add(fx.Current());
            orphan_faces.push_back(fx.Current());
            has_orphans = true;
        }
    }

    // 3. 正常 STEP は素通し (= zero-overhead)
    if (!has_orphans) return compound;

    // 4. 縫合 → Shell ごとに MakeSolid → 新 compound 構築
    sewer.Perform();
    TopoDS_Shape sewn = sewer.SewedShape();

    BRep_Builder bb;
    TopoDS_Compound new_compound;
    bb.MakeCompound(new_compound);
    for (const auto& s : existing_solids) bb.Add(new_compound, s);
    for (TopExp_Explorer sx(sewn, TopAbs_SHELL); sx.More(); sx.Next()) {
        BRepBuilderAPI_MakeSolid mk(TopoDS::Shell(sx.Current()));
        if (mk.IsDone()) bb.Add(new_compound, mk.Solid());
    }

    // 5. colormap キー remap (color path のみ)
    if (colorMap) {
        for (const auto& old_face : orphan_faces) {
            uint64_t old_id = reinterpret_cast<uint64_t>(old_face.TShape().get());
            auto it = colorMap->find(old_id);
            if (it == colorMap->end()) continue;
            if (sewer.IsModified(old_face)) {
                uint64_t new_id = reinterpret_cast<uint64_t>(
                    sewer.Modified(old_face).TShape().get());
                (*colorMap)[new_id] = it->second;
            }
        }
    }

    return new_compound;
}

// ==================== Builders (solid → solid with history) ====================
//
// out_history is built from composable relay maps shared by boolean (copy-based)
// and shell/fillet/chamfer (no copy):
//   relay_from_builder  {result/pre → src}  (all builders)
//   relay_from_pair     {post → pre}        (copy-based only)
//   relay_into_history  compose → flat [post, src] pairs
// relay_into_history emits only the outermost map's keys (the real result
// faces), so no bogus pre/src-only ids leak in.

// {dest face → src face} for the faces of `dest` that `relation` (Modified or
// Generated) derives from `src`, plus src faces kept unchanged in `dest`.
template <typename Builder>
static void relay_from_builder(
    Builder& builder,
    const TopoDS_Shape& src,
    const TopoDS_Shape& dest,
    std::unordered_map<uint64_t, uint64_t>& relay,
    BRepTools_History::TRelationType relation)
{
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> dest_faces;
    TopExp::MapShapes(dest, TopAbs_FACE, dest_faces);
    for (TopExp_Explorer ex(src, TopAbs_FACE); ex.More(); ex.Next()) {
        const TopoDS_Shape& sf = ex.Current();
        uint64_t src_id = reinterpret_cast<uint64_t>(sf.TShape().get());
        if (dest_faces.Contains(sf)) relay[src_id] = src_id;
        const NCollection_List<TopoDS_Shape>& images = relation == BRepTools_History::TRelationType_Generated ? builder.Generated(sf) : builder.Modified(sf);
        for (NCollection_List<TopoDS_Shape>::Iterator it(images); it.More(); it.Next()) {
            if (dest_faces.Contains(it.Value())) relay[reinterpret_cast<uint64_t>(it.Value().TShape().get())] = src_id;
        }
    }
}

// {post → pre} by index (BRepBuilderAPI_Copy preserves traversal order).
static void relay_from_pair(
    const TopoDS_Shape& pre_shape,
    const TopoDS_Shape& post_shape,
    std::unordered_map<uint64_t, uint64_t>& relay)
{
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> pre_map, post_map;
    TopExp::MapShapes(pre_shape, TopAbs_FACE, pre_map);
    TopExp::MapShapes(post_shape, TopAbs_FACE, post_map);
    // pre_map and post_map have the same size because the copy preserves topology.
    for (int i = 1; i <= pre_map.Extent(); ++i) {
        uint64_t pre_id = reinterpret_cast<uint64_t>(pre_map(i).TShape().get());
        uint64_t post_id = reinterpret_cast<uint64_t>(post_map(i).TShape().get());
        relay[post_id] = pre_id;
    }
}

// Emit [post, src] pairs. relay2==null: flatten relay1 (its keys are final).
// relay2!=null: iterate relay2 keys (post) and resolve post→pre→src via relay1.
static void relay_into_history(
    const std::unordered_map<uint64_t, uint64_t>* relay1,
    const std::unordered_map<uint64_t, uint64_t>* relay2,
    rust::Vec<uint64_t>& out)
{
    if (relay2 == nullptr) {
        for (const auto& kv : *relay1) {
            out.push_back(kv.first);
            out.push_back(kv.second);
        }
    } else {
        for (const auto& kv : *relay2) {
            auto it = relay1->find(kv.second);
            if (it == relay1->end()) continue;
            out.push_back(kv.first);
            out.push_back(it->second);
        }
    }
}

// Evaluate any boolean expression in DNF on N solids via BOPAlgo_CellsBuilder.
// 1 回の Perform() で全交差を計算し、clause ごとに AddToResult を呼ぶ。
std::unique_ptr<std::vector<TopoDS_Solid>> builder_cells(
    const std::vector<TopoDS_Solid>& solids,
    rust::Slice<const int64_t> clauses,
    rust::Vec<uint64_t>& out_history)
{
    if (solids.empty() || clauses.size() == 0) throw std::runtime_error("no solids or clauses");

    // BOPAlgo_CellsBuilder は引数 N≥2 を想定するため、単一 solid の場合は
    // deep copy のみで返す (DNF clause が `[+1, 0]` の単純ケース)。
    if (solids.size() == 1 && clauses.size() == 2 && clauses[0] == 1 && clauses[1] == 0) {
        BRepBuilderAPI_Copy copier(solids[0], true, true);
        // No builder: relay_from_pair gives {post → pre==src}; flatten it.
        std::unordered_map<uint64_t, uint64_t> relay;
        relay_from_pair(solids[0], copier.Shape(), relay);
        relay_into_history(&relay, nullptr, out_history);
        return solids_of(copier.Shape());
    }

    BOPAlgo_CellsBuilder cb;
    NCollection_List<TopoDS_Shape> args;
    for (const auto& s : solids) args.Append(s);
    cb.SetArguments(args);
    // Mendy CAD: the arguments may be shared with earlier results, which must stay as they are.
    cb.SetNonDestructive(true);
    // Mendy CAD: on every core, with oriented boxes to rule out pairs early.
#ifndef __wasm__
    cb.SetRunParallel(true);
#endif
    cb.SetUseOBB(true);
    cb.Perform();
    if (cb.HasErrors()) throw std::runtime_error("BOPAlgo_CellsBuilder reported errors");

    const int material = 1;
    NCollection_List<TopoDS_Shape> take, avoid;
    // Mendy CAD: all of them joined: every piece belongs to the result. One
    // by one, 400 of them took ten times as long as finding where they meet.
    bool every = clauses.size() == 2 * solids.size();
    for (size_t i = 0; every && i < solids.size(); ++i) every = clauses[2 * i] == static_cast<int64_t>(i) + 1 && clauses[2 * i + 1] == 0;
    if (every) cb.AddAllToResult(material);
    for (size_t i = 0; !every && i < clauses.size(); ++i) {
        int64_t lit = clauses[i];
        if (lit == 0) {
            if (!take.IsEmpty()) {
                cb.AddToResult(take, avoid, material);
            }
            take.Clear();
            avoid.Clear();
            continue;
        }
        int64_t idx = (lit > 0 ? lit : -lit) - 1;
        if (idx < 0 || idx >= static_cast<int64_t>(solids.size())) throw std::runtime_error("clause literal out of range");
        if (lit > 0) take.Append(solids[static_cast<size_t>(idx)]);
        else         avoid.Append(solids[static_cast<size_t>(idx)]);
    }
    cb.RemoveInternalBoundaries();

    std::unordered_map<uint64_t, uint64_t> relay1, relay2;
    // One call over all operands maps cb.Shape()'s faces once, not once per operand.
    relay_from_builder(cb, compound_of(solids), cb.Shape(), relay1, BRepTools_History::TRelationType_Modified);

    // Mendy CAD: with the display triangulation, so that faces the operation
    // left as they were are not meshed again.
    BRepBuilderAPI_Copy copier(cb.Shape(), true, true);
    relay_from_pair(cb.Shape(), copier.Shape(), relay2);
    relay_into_history(&relay1, &relay2, out_history);
    return solids_of(copier.Shape());
}

// Where faces round a cylinder were merged, a hole may be left a whole turn
// beside its face. Such a hole is neither meshed nor measured.
static void bring_holes_in(const TopoDS_Shape& shape) {
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face face = TopoDS::Face(x.Current().Oriented(TopAbs_FORWARD));
        TopLoc_Location loc;
        const Handle(Geom_Surface) surface = BRep_Tool::Surface(face, loc);
        if (surface.IsNull() || !surface->IsUPeriodic()) continue;
        const double turn = surface->UPeriod();
        const TopoDS_Wire outer = BRepTools::OuterWire(face);
        if (outer.IsNull()) continue;
        double u0 = 0.0, u1 = 0.0, v0 = 0.0, v1 = 0.0;
        BRepTools::UVBounds(face, outer, u0, u1, v0, v1);
        for (TopExp_Explorer w(face, TopAbs_WIRE); w.More(); w.Next()) {
            const TopoDS_Wire wire = TopoDS::Wire(w.Current());
            if (wire.IsSame(outer)) continue;
            double a0 = 0.0, a1 = 0.0, b0 = 0.0, b1 = 0.0;
            BRepTools::UVBounds(face, wire, a0, a1, b0, b1);
            if (a0 > u0 - 1e-4 && a1 < u1 + 1e-4) continue;
            const double by = turn * std::ceil((u0 - 1e-4 - a0) / turn);
            if (std::abs(by) < turn * 0.5 || a1 + by > u1 + 1e-4) continue;
            BRep_Builder builder;
            for (TopExp_Explorer e(wire, TopAbs_EDGE); e.More(); e.Next()) {
                const TopoDS_Edge& edge = TopoDS::Edge(e.Current());
                if (BRep_Tool::IsClosed(edge, face)) continue;
                double from = 0.0, to = 0.0;
                const Handle(Geom2d_Curve) curve = BRep_Tool::CurveOnSurface(edge, face, from, to);
                if (curve.IsNull()) continue;
                Handle(Geom2d_Curve) there = Handle(Geom2d_Curve)::DownCast(curve->Copy());
                there->Translate(gp_Vec2d(by, 0.0));
                builder.UpdateEdge(edge, there, face, BRep_Tool::Tolerance(edge));
            }
        }
    }
}

// Unify shared faces / collinear edges. `out_history` is populated with
// flat [new_id, old_id, ...] pairs covering every old face that survived
// (either unchanged, or merged into a result face); identical layout to
// `builder_boolean`'s history.
std::unique_ptr<TopoDS_Solid> builder_clean(
    const TopoDS_Solid& shape,
    rust::Vec<uint64_t>& out_history)
{
    ShapeUpgrade_UnifySameDomain unifier(shape, true, true, true);
    unifier.AllowInternalEdges(false);
    unifier.Build();

    bring_holes_in(unifier.Shape());
    auto result = to_solid(unifier.Shape());

    Handle(BRepTools_History) history = unifier.History();
    if (!history.IsNull()) {
        for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
            const TopoDS_Shape& old_face = ex.Current();
            uint64_t old_id = reinterpret_cast<uint64_t>(old_face.TShape().get());
            if (history->IsRemoved(old_face)) continue;
            const NCollection_List<TopoDS_Shape>& mods = history->Modified(old_face);
            if (mods.IsEmpty()) {
                // Unchanged: TShape* is the same in the result.
                out_history.push_back(old_id);
                out_history.push_back(old_id);
            } else {
                // Merged: use only the first resulting face (first-found wins).
                uint64_t new_id = reinterpret_cast<uint64_t>(mods.First().TShape().get());
                out_history.push_back(new_id);
                out_history.push_back(old_id);
            }
        }
    }
    return result;
}

// ==================== Transforms (solid → solid, no history) ====================

std::unique_ptr<TopoDS_Solid> transform_translate(
    const TopoDS_Solid& shape,
    double tx, double ty, double tz)
{
    gp_Trsf trsf;
    trsf.SetTranslation(gp_Vec(tx, ty, tz));
    return to_solid(shape.Moved(TopLoc_Location(trsf)));
}

std::unique_ptr<TopoDS_Solid> transform_rotate(
    const TopoDS_Solid& shape,
    double ox, double oy, double oz,
    double dx, double dy, double dz,
    double angle)
{
    gp_Trsf trsf;
    trsf.SetRotation(gp_Ax1(gp_Pnt(ox, oy, oz), gp_Dir(dx, dy, dz)), angle);
    return to_solid(shape.Moved(TopLoc_Location(trsf)));
}

std::unique_ptr<TopoDS_Solid> transform_scale(
    const TopoDS_Solid& shape,
    double cx, double cy, double cz,
    double factor)
{
    gp_Trsf trsf;
    trsf.SetScale(gp_Pnt(cx, cy, cz), factor);
    BRepBuilderAPI_Transform transform(shape, trsf, true);
    return to_solid(transform.Shape());
}

std::unique_ptr<TopoDS_Solid> transform_mirror(
    const TopoDS_Solid& shape,
    double ox, double oy, double oz,
    double nx, double ny, double nz)
{
    gp_Trsf trsf;
    trsf.SetMirror(gp_Ax2(gp_Pnt(ox, oy, oz), gp_Dir(nx, ny, nz)));
    BRepBuilderAPI_Transform transform(shape, trsf, true);
    return to_solid(transform.Shape());
}

// ==================== Shape Queries ====================

double shape_volume(const TopoDS_Solid& shape) {
    return guarded_or<double>(0.0, [&]() -> double {
    GProp_GProps props;
    BRepGProp::VolumeProperties(shape, props);
    return props.Mass();
    });
}

// Mendy CAD: the volume of `a` less that of `b`, where the two share most of
// their faces (a body and the same body with faces unified). A face's share
// of the volume (the flux through it) is the same in both, so only the faces
// not shared, with their sides, are integrated.
double volume_change(const TopoDS_Solid& a, const TopoDS_Solid& b) {
    return guarded_or<double>(0.0, [&]() -> double {
    struct Key { size_t operator()(const TopoDS_Shape& s) const { return std::hash<const void*>()(s.TShape().get()) ^ static_cast<size_t>(s.Orientation()); } };
    struct Same { bool operator()(const TopoDS_Shape& x, const TopoDS_Shape& y) const { return x.IsEqual(y); } };
    std::unordered_set<TopoDS_Shape, Key, Same> in_a, in_b;
    for (TopExp_Explorer x(a, TopAbs_FACE); x.More(); x.Next()) in_a.insert(x.Current());
    for (TopExp_Explorer x(b, TopAbs_FACE); x.More(); x.Next()) in_b.insert(x.Current());
    auto share = [](const std::unordered_set<TopoDS_Shape, Key, Same>& of, const std::unordered_set<TopoDS_Shape, Key, Same>& not_in) {
        BRep_Builder builder;
        TopoDS_Compound c;
        builder.MakeCompound(c);
        bool any = false;
        for (const auto& f : of) {
            if (not_in.count(f)) continue;
            builder.Add(c, f);
            any = true;
        }
        if (!any) return 0.0;
        GProp_GProps props;
        BRepGProp::VolumeProperties(c, props, false);
        return props.Mass();
    };
    return share(in_a, in_b) - share(in_b, in_a);
    });
}

void shape_center_of_mass(const TopoDS_Solid& shape,
    double& x, double& y, double& z)
{
    guarded_void([&] {
    GProp_GProps props;
    BRepGProp::VolumeProperties(shape, props);
    gp_Pnt com = props.CentreOfMass();
    x = com.X(); y = com.Y(); z = com.Z();
    });
}

void shape_inertia_tensor(const TopoDS_Solid& shape,
    double& m00, double& m01, double& m02,
    double& m10, double& m11, double& m12,
    double& m20, double& m21, double& m22)
{
    guarded_void([&] {
    // OCCT's MatrixOfInertia() is expressed about the center of mass, but the
    // Rust-side API returns the tensor about the world origin so collections
    // can aggregate by plain matrix sum (parallel-axis theorem is already
    // folded in). Shift here with I_world = I_com + m·(|d|² I - d⊗d),
    // where d = COM vector from world origin, m = volume (uniform density).
    GProp_GProps props;
    BRepGProp::VolumeProperties(shape, props);
    gp_Mat ic = props.MatrixOfInertia();
    gp_Pnt com = props.CentreOfMass();
    double mass = props.Mass();
    double dx = com.X(), dy = com.Y(), dz = com.Z();
    double d2 = dx*dx + dy*dy + dz*dz;
    m00 = ic.Value(1,1) + mass * (d2 - dx*dx);
    m11 = ic.Value(2,2) + mass * (d2 - dy*dy);
    m22 = ic.Value(3,3) + mass * (d2 - dz*dz);
    m01 = ic.Value(1,2) - mass * dx * dy;
    m02 = ic.Value(1,3) - mass * dx * dz;
    m12 = ic.Value(2,3) - mass * dy * dz;
    m10 = m01; m20 = m02; m21 = m12;
    });
}

bool shape_contains_point(const TopoDS_Solid& shape, double x, double y, double z) {
    return guarded_or<bool>(false, [&]() -> bool {
    BRepClass3d_SolidClassifier classifier(shape, gp_Pnt(x, y, z), 1e-6);
    return classifier.State() == TopAbs_IN;
    });
}

// Mendy CAD: the least and the most of a*cos(t) + b*sin(t) from t0 to t1.
static std::pair<double, double> wave_range(double a, double b, double t0, double t1) {
    const auto f = [&](double t) { return a * std::cos(t) + b * std::sin(t); };
    double lo = std::min(f(t0), f(t1)), hi = std::max(f(t0), f(t1));
    const double top = std::atan2(b, a), most = std::hypot(a, b);
    const auto within = [&](double t) { return t + std::ceil((t0 - t) / (2.0 * M_PI)) * 2.0 * M_PI <= t1; };
    if (within(top)) hi = most;
    if (within(top + M_PI)) lo = -most;
    return {lo, hi};
}

// Mendy CAD: BndLib makes the box of a torus from the poles of a surface
// around it, which is too large (issue 81). Here it is that of the piece of
// the torus between the parameters of the face.
static bool torus_box(const TopoDS_Face& face, Bnd_Box& box) {
    const BRepAdaptor_Surface surf(face);
    if (surf.GetType() != GeomAbs_Torus) return false;
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    if (!(u1 > u0 && v1 > v0)) return false;
    const gp_Torus t = surf.Torus();
    const gp_Ax3& at = t.Position();
    const double R = t.MajorRadius(), r = t.MinorRadius();
    double lo[3], hi[3];
    for (int k = 0; k < 3; k++) {
        const int i = k + 1;
        const double c = at.Location().Coord(i), up = at.Direction().Coord(i);
        const auto g = wave_range(at.XDirection().Coord(i), at.YDirection().Coord(i), u0, u1);
        // For each v it is linear in g: its ends are at the ends of g.
        const auto x = wave_range(r * g.first, r * up, v0, v1), y = wave_range(r * g.second, r * up, v0, v1);
        lo[k] = c + std::min(R * g.first + x.first, R * g.second + y.first);
        hi[k] = c + std::max(R * g.first + x.second, R * g.second + y.second);
    }
    box.Update(lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]);
    box.Enlarge(BRep_Tool::Tolerance(face));
    return true;
}

void shape_bounding_box(const TopoDS_Solid& shape,
    double& xmin, double& ymin, double& zmin,
    double& xmax, double& ymax, double& zmax)
{
    guarded_void([&] {
    Bnd_Box box;
    std::vector<TopoDS_Face> rest;
    bool rings = false;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face face = TopoDS::Face(x.Current());
        if (torus_box(face, box)) rings = true;
        else rest.push_back(face);
    }
    if (!rings) BRepBndLib::Add(shape, box, false);
    else for (const TopoDS_Face& face : rest) BRepBndLib::Add(face, box, false);
    box.Get(xmin, ymin, zmin, xmax, ymax, zmax);
    });
}

// Mendy CAD: the box of what is really there, for the sizes that are shown.
// BRepBndLib makes that of a free form from its poles, which reach farther out
// than the shape (issue 85).
struct TightBox {
    double lo[3] = {1e300, 1e300, 1e300}, hi[3] = {-1e300, -1e300, -1e300};

    void add(const gp_Pnt& p) {
        for (int k = 0; k < 3; k++) {
            lo[k] = std::min(lo[k], p.Coord(k + 1));
            hi[k] = std::max(hi[k], p.Coord(k + 1));
        }
    }
    void add(const Bnd_Box& b) {
        if (b.IsVoid()) return;
        double v[6];
        b.Get(v[0], v[1], v[2], v[3], v[4], v[5]);
        add(gp_Pnt(v[0], v[1], v[2]));
        add(gp_Pnt(v[3], v[4], v[5]));
    }
    bool has(const Bnd_Box& b) const {
        double v[6];
        b.Get(v[0], v[1], v[2], v[3], v[4], v[5]);
        for (int k = 0; k < 3; k++) if (v[k] < lo[k] || v[k + 3] > hi[k]) return false;
        return true;
    }
    // How far a point is beyond it, to one side.
    double beyond(const gp_Pnt& p, int side) const {
        const int k = side / 2;
        return side % 2 ? p.Coord(k + 1) - hi[k] : lo[k] - p.Coord(k + 1);
    }

    void edge(const TopoDS_Edge& e) {
        if (BRep_Tool::Degenerated(e)) return;
        const BRepAdaptor_Curve c(e);
        const double a = c.FirstParameter(), b = c.LastParameter();
        add(c.Value(a));
        add(c.Value(b));
        if (c.GetType() == GeomAbs_Line) return;
        const int n = std::min(2000, 16 * (c.GetType() == GeomAbs_BSplineCurve ? std::max(1, c.NbKnots() - 1) : 1));
        std::vector<gp_Pnt> p;
        for (int i = 0; i <= n; i++) p.push_back(c.Value(a + (b - a) * i / n));
        for (int side = 0; side < 6; side++) {
            int best = 0;
            for (int i = 1; i <= n; i++) if (beyond(p[i], side) > beyond(p[best], side)) best = i;
            double t = a + (b - a) * best / n, far = beyond(p[best], side);
            gp_Pnt at = p[best];
            for (double step = (b - a) / n; step > (b - a) * 1e-7; step /= 2) {
                for (const double s : {t - step, t + step}) {
                    if (s < a || s > b) continue;
                    const gp_Pnt q = c.Value(s);
                    if (beyond(q, side) > far) { far = beyond(q, side); at = q; t = s; }
                }
            }
            add(at);
        }
    }

    void free_form(const TopoDS_Face& face) {
        for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) edge(TopoDS::Edge(x.Current()));
        const BRepAdaptor_Surface s(face);
        double u0, u1, v0, v1;
        BRepTools::UVBounds(face, u0, u1, v0, v1);
        if (!(u1 > u0 && v1 > v0)) return;
        const bool spline = s.GetType() == GeomAbs_BSplineSurface;
        const int nu = std::clamp(spline ? 3 * (s.NbUKnots() - 1) : 32, 8, 400), nv = std::clamp(spline ? 3 * (s.NbVKnots() - 1) : 32, 8, 20000 / nu);
        const double du = (u1 - u0) / nu, dv = (v1 - v0) / nv;
        std::vector<gp_Pnt> p;
        p.reserve((nu + 1) * (nv + 1));
        for (int i = 0; i <= nu; i++) for (int j = 0; j <= nv; j++) p.push_back(s.Value(u0 + du * i, v0 + dv * j));
        BRepTopAdaptor_FClass2d where(face, 1e-9);
        const auto inside = [&](double u, double v) { return where.Perform(gp_Pnt2d(u, v)) != TopAbs_OUT; };
        for (int side = 0; side < 6; side++) {
            // The farthest of those on the face that are out of the box.
            std::vector<int> out;
            for (int i = 0; i < (int)p.size(); i++) if (beyond(p[i], side) > -1e-3 * (hi[side / 2] - lo[side / 2])) out.push_back(i);
            std::sort(out.begin(), out.end(), [&](int a, int b) { return beyond(p[a], side) > beyond(p[b], side); });
            for (const int i : out) {
                double u = u0 + du * (i / (nv + 1)), v = v0 + dv * (i % (nv + 1)), far = beyond(p[i], side);
                if (!inside(u, v)) continue;
                gp_Pnt at = p[i];
                for (double f = 1; f > 1e-5; f /= 2) {
                    const double now[2] = {u, v};
                    for (const auto& d : {std::pair{-1, 0}, {1, 0}, {0, -1}, {0, 1}, {1, 1}, {1, -1}, {-1, 1}, {-1, -1}}) {
                        const double a = now[0] + du * f * d.first, b = now[1] + dv * f * d.second;
                        if (a < u0 || a > u1 || b < v0 || b > v1) continue;
                        const gp_Pnt q = s.Value(a, b);
                        if (beyond(q, side) > far && inside(a, b)) { far = beyond(q, side); at = q; u = a; v = b; }
                    }
                }
                add(at);
                break;
            }
        }
    }
};

void shape_tight_box(const TopoDS_Solid& shape,
    double& xmin, double& ymin, double& zmin,
    double& xmax, double& ymax, double& zmax)
{
    guarded_void([&] {
    TightBox box;
    std::vector<TopoDS_Face> late;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face face = TopoDS::Face(x.Current());
        const GeomAbs_SurfaceType type = BRepAdaptor_Surface(face, false).GetType();
        Bnd_Box one;
        if (type == GeomAbs_Torus && torus_box(face, one)) { box.add(one); continue; }
        if (type == GeomAbs_Cylinder || type == GeomAbs_Cone || type == GeomAbs_Sphere) { BRepBndLib::Add(face, one, false); box.add(one); continue; }
        if (type != GeomAbs_Plane) { late.push_back(face); continue; }
        // A flat face reaches as far as its edges.
        bool simple = true;
        for (TopExp_Explorer e(face, TopAbs_EDGE); e.More() && simple; e.Next()) {
            const TopoDS_Edge edge = TopoDS::Edge(e.Current());
            if (BRep_Tool::Degenerated(edge)) continue;
            const GeomAbs_CurveType c = BRepAdaptor_Curve(edge).GetType();
            simple = c == GeomAbs_Line || c == GeomAbs_Circle || c == GeomAbs_Ellipse;
        }
        if (simple) { BRepBndLib::Add(face, one, false); box.add(one); }
        else for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next()) box.edge(TopoDS::Edge(e.Current()));
    }
    for (const TopoDS_Face& face : late) {
        Bnd_Box one;
        BRepBndLib::Add(face, one, false);
        if (one.IsVoid() || box.has(one)) continue;
        box.free_form(face);
    }
    if (box.lo[0] > box.hi[0]) return;
    xmin = box.lo[0]; ymin = box.lo[1]; zmin = box.lo[2];
    xmax = box.hi[0]; ymax = box.hi[1]; zmax = box.hi[2];
    });
}

// ==================== Meshing ====================

static int wires_of(const TopoDS_Face& face) {
    int n = 0;
    for (TopoDS_Iterator it(face); it.More(); it.Next()) n += it.Value().ShapeType() == TopAbs_WIRE;
    return n;
}

// The parameters of an extruded face for its triangulation: along the
// extrusion they count for little, so that each triangle spans as little of
// the curve as its points allow, as the rungs of a ladder. No points inside.
class LadderRange : public BRepMesh_DefaultRangeSplitter {
protected:
    void computeDelta(const double lengthU, const double lengthV) override {
        BRepMesh_DefaultRangeSplitter::computeDelta(lengthU, lengthV);
        const double u = GetRangeU().second - GetRangeU().first, v = GetRangeV().second - GetRangeV().first;
        if (u > 0.0 && v > 0.0) {
            myDelta.first = u;
            myDelta.second = 20.0 * v;
        }
    }
};

class LadderFactory : public BRepMesh_MeshAlgoFactory {
public:
    Handle(IMeshTools_MeshAlgo) GetAlgo(const GeomAbs_SurfaceType type, const IMeshTools_Parameters& p) const override {
        if (type == GeomAbs_SurfaceOfExtrusion) return new BRepMesh_DelaunayNodeInsertionMeshAlgo<LadderRange, BRepMesh_DelaunayBaseMeshAlgo>();
        return BRepMesh_MeshAlgoFactory::GetAlgo(type, p);
    }
};

// Whether a triangle leaves the face: its plane is turned from the surface at
// a corner by more than a piece of the curve between two points may be.
static bool strays(const TopoDS_Face& face, double angular) {
    TopLoc_Location at;
    const Handle(Poly_Triangulation)& t = BRep_Tool::Triangulation(face, at);
    if (t.IsNull() || !t->HasUVNodes()) return true;
    const BRepAdaptor_Surface surface(face, false);
    std::vector<gp_Dir> normals;
    normals.reserve(t->NbNodes());
    for (int i = 1; i <= t->NbNodes(); ++i) {
        const gp_Pnt2d uv = t->UVNode(i);
        gp_Pnt p;
        gp_Vec u, v;
        surface.D1(uv.X(), uv.Y(), p, u, v);
        const gp_Vec n = u.Crossed(v);
        if (n.SquareMagnitude() < 1e-20) return true;
        normals.push_back(gp_Dir(n));
    }
    const double least = std::cos(std::min(std::max(angular, 0.1) * 1.2, 1.5));
    for (int k = 1; k <= t->NbTriangles(); ++k) {
        int n[3];
        t->Triangle(k).Get(n[0], n[1], n[2]);
        const gp_Pnt a = t->Node(n[0]).Transformed(at), b = t->Node(n[1]).Transformed(at), c = t->Node(n[2]).Transformed(at);
        const gp_Vec ab(a, b), ac(a, c), bc(b, c);
        const gp_Vec m = ab.Crossed(ac);
        // (A sliver has no plane to speak of.)
        const double longest = std::max(ab.SquareMagnitude(), std::max(ac.SquareMagnitude(), bc.SquareMagnitude()));
        if (m.Magnitude() < 1e-4 * longest) continue;
        const gp_Dir plane(m);
        for (int i : n) if (std::abs(plane.Dot(normals[i - 1])) < least) return true;
    }
    return false;
}

// Mendy CAD: a whole torus is a grid, with no need to look for the points
// inside one by one, which takes BRepMesh a tenth of a second and more for
// each (issue 82). As fine as that makes it. False: it is not one, or not
// bounded by its own two seams alone.
static bool ring_mesh(const TopoDS_Face& face, double linear, double angular, bool relative) {
    TopLoc_Location whole;
    const GeomAdaptor_Surface surf(BRep_Tool::Surface(face, whole));
    if (surf.GetType() != GeomAbs_Torus || wires_of(face) != 1) return false;
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> edges;
    TopExp::MapShapes(face, TopAbs_EDGE, edges);
    if (edges.Extent() != 2) return false;
    for (int i = 1; i <= 2; i++) {
        if (!BRep_Tool::IsClosed(TopoDS::Edge(edges(i)), face)) return false;
    }
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    const double round = 2.0 * M_PI;
    if (std::abs(u1 - u0 - round) > 1e-6 || std::abs(v1 - v0 - round) > 1e-6) return false;
    const double R = surf.Torus().MajorRadius(), r = surf.Torus().MinorRadius();
    if (r <= 0.0 || R <= r) return false;
    // How far a chord may be from its arc.
    const double off = relative ? linear * 2.0 * (R + r) : linear;
    const auto steps = [&](double radius) {
        double step = angular / 2.0;
        if (off < radius) step = std::min(step, 2.0 * std::acos(1.0 - off / radius));
        return static_cast<int>(std::ceil(round / std::clamp(step, round / 2000.0, round / 8.0)));
    };
    const int nu = steps(R + r), nv = steps(r), row = nu + 1;
    // The surface may have a place of its own in the face: triangles only get
    // that of the face.
    const TopLoc_Location at = face.Location();
    const gp_Trsf own = (at.Inverted() * whole).Transformation();
    Handle(Poly_Triangulation) t = new Poly_Triangulation(row * (nv + 1), 2 * nu * nv, true);
    const auto node = [&](int i, int j) { return j * row + i + 1; };
    for (int j = 0; j <= nv; j++) {
        for (int i = 0; i <= nu; i++) {
            const double u = u0 + round * i / nu, v = v0 + round * j / nv;
            // The two sides of a seam are the very same points.
            t->SetNode(node(i, j), surf.Value(u0 + round * (i % nu) / nu, v0 + round * (j % nv) / nv).Transformed(own));
            t->SetUVNode(node(i, j), gp_Pnt2d(u, v));
        }
    }
    int k = 1;
    for (int j = 0; j < nv; j++) {
        for (int i = 0; i < nu; i++) {
            t->SetTriangle(k++, Poly_Triangle(node(i, j), node(i + 1, j), node(i + 1, j + 1)));
            t->SetTriangle(k++, Poly_Triangle(node(i, j), node(i + 1, j + 1), node(i, j + 1)));
        }
    }
    t->Deflection(off);
    // The seams, on the grid: each has two sides.
    Handle(Poly_PolygonOnTriangulation) sides[2][2];
    for (int e = 0; e < 2; e++) {
        for (int side = 0; side < 2; side++) {
            const TopoDS_Edge edge = TopoDS::Edge(edges(e + 1).Oriented(side == 0 ? TopAbs_FORWARD : TopAbs_REVERSED));
            double a, b;
            const Handle(Geom2d_Curve) c = BRep_Tool::CurveOnSurface(edge, TopoDS::Face(face.Oriented(TopAbs_FORWARD)), a, b);
            if (c.IsNull()) return false;
            const int n = std::abs(c->Value(b).X() - c->Value(a).X()) > 1.0 ? nu : nv;
            Handle(Poly_PolygonOnTriangulation) line = new Poly_PolygonOnTriangulation(n + 1, true);
            for (int i = 0; i <= n; i++) {
                const double x = a + (b - a) * i / n;
                const gp_Pnt2d q = c->Value(x);
                const double gu = (q.X() - u0) / round * nu, gv = (q.Y() - v0) / round * nv;
                const int iu = static_cast<int>(std::lround(gu)), iv = static_cast<int>(std::lround(gv));
                if (std::abs(gu - iu) > 1e-3 || std::abs(gv - iv) > 1e-3 || iu < 0 || iu > nu || iv < 0 || iv > nv) return false;
                line->SetNode(i + 1, node(iu, iv));
                line->SetParameter(i + 1, x);
            }
            line->Deflection(off);
            sides[e][side] = line;
        }
    }
    BRep_Builder builder;
    builder.UpdateFace(face, t);
    for (int e = 0; e < 2; e++) builder.UpdateEdge(TopoDS::Edge(edges(e + 1)), sides[e][0], sides[e][1], t, at);
    return true;
}

// Where a surface is cut along one of its two parameters, so that its curves
// that way turn by no more than `angular` and leave their chords by no more
// than `off` from one place to the next. Empty: it has a crease.
static std::vector<double> places_along(const BRepAdaptor_Surface& s, bool along_u, double a, double b, double c, double d, double angular, double off) {
    const int lines = 7;
    const int spans = along_u ? s.NbUKnots() - 1 : s.NbVKnots() - 1;
    const int n = std::clamp(6 * spans, 48, 3000);
    std::vector<double> sum(n + 1, 0.0);
    std::vector<gp_Pnt> p(lines);
    std::vector<gp_Vec> t(lines);
    for (int i = 0; i <= n; i++) {
        const double x = a + (b - a) * i / n;
        double most = 0.0;
        for (int l = 0; l < lines; l++) {
            const double y = c + (d - c) * l / (lines - 1);
            gp_Pnt q;
            gp_Vec du, dv;
            if (along_u) s.D1(x, y, q, du, dv);
            else s.D1(y, x, q, du, dv);
            const gp_Vec now = along_u ? du : dv;
            if (now.SquareMagnitude() < 1e-24 || du.Crossed(dv).SquareMagnitude() < 1e-30) return {};
            if (i > 0) {
                const double turn = now.Angle(t[l]);
                if (turn > 0.35) return {};
                most = std::max(most, std::max(turn / angular, std::sqrt(turn * q.Distance(p[l]) / (8.0 * off))));
            }
            p[l] = q;
            t[l] = now;
        }
        if (i > 0) sum[i] = sum[i - 1] + most;
    }
    const int parts = std::max(2, static_cast<int>(std::ceil(sum[n] - 1e-6)));
    std::vector<double> out = {a};
    int i = 1;
    for (int k = 1; k < parts; k++) {
        const double want = sum[n] * k / parts;
        while (i < n && sum[i] < want) i++;
        const double step = sum[i] - sum[i - 1];
        // (Straight: evenly.)
        out.push_back(sum[n] < 1e-9 ? a + (b - a) * k / parts : a + (b - a) * (i - 1 + (step > 0.0 ? (want - sum[i - 1]) / step : 0.0)) / n);
    }
    out.push_back(b);
    return out;
}

// The places of an edge that a face beside it has points at already.
static std::vector<double> places_taken(const TopoDS_Edge& edge) {
    const Handle(BRep_TEdge) te = Handle(BRep_TEdge)::DownCast(edge.TShape());
    std::vector<double> out;
    if (te.IsNull()) return out;
    const auto& reps = te->Curves();
    for (std::remove_cv_t<std::remove_reference_t<decltype(reps)>>::Iterator it(reps); it.More(); it.Next()) {
        if (!it.Value()->IsPolygonOnTriangulation()) continue;
        const Handle(Poly_PolygonOnTriangulation)& line = it.Value()->PolygonOnTriangulation();
        if (line.IsNull() || !line->HasParameters() || line->NbNodes() < 2) continue;
        for (int i = 1; i <= line->NbNodes(); i++) out.push_back(line->Parameter(i));
        break;
    }
    return out;
}

// Mendy CAD: a free form bounded by the four sides of its parameters is a
// grid, as fine each way as it bends that way. BRepMesh wants triangles about
// as wide as they are long, and a thin wire gets hundreds of thousands of them
// (issue 86). A side that has points already, from the face beside it, keeps
// those. False: it is not such a face.
static bool grid_mesh(const TopoDS_Face& given, double linear, double angular, bool relative) {
    const TopoDS_Face face = TopoDS::Face(given.Oriented(TopAbs_FORWARD));
    if (wires_of(face) != 1) return false;
    const BRepAdaptor_Surface s(face, false);
    if (s.GetType() != GeomAbs_BSplineSurface) return false;
    double u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    if (!(u1 > u0 && v1 > v0)) return false;
    struct Border { TopoDS_Edge edge; Handle(Geom2d_Curve) c; double a, b; bool forward; std::vector<double> at; std::vector<int> nodes; };
    // At the least v, the most u, the most v, the least u; each from the
    // least to the most of its parameter.
    Border sides[4];
    bool have[4] = {};
    int uses = 0;
    for (TopExp_Explorer x(face, TopAbs_EDGE); x.More(); x.Next()) {
        if (++uses > 4) return false;
        Border one;
        one.edge = TopoDS::Edge(x.Current());
        if (BRep_Tool::Degenerated(one.edge)) return false;
        one.c = BRep_Tool::CurveOnSurface(one.edge, face, one.a, one.b);
        if (one.c.IsNull()) return false;
        const gp_Pnt2d p = one.c->Value(one.a), q = one.c->Value(one.b);
        const double eu = 1e-5 * (u1 - u0), ev = 1e-5 * (v1 - v0);
        int k = -1;
        const auto on = [&](double w, double to, double e) { return std::abs(w - to) < e; };
        if (on(p.Y(), v0, ev) && on(q.Y(), v0, ev)) k = 0;
        else if (on(p.Y(), v1, ev) && on(q.Y(), v1, ev)) k = 2;
        else if (on(p.X(), u1, eu) && on(q.X(), u1, eu)) k = 1;
        else if (on(p.X(), u0, eu) && on(q.X(), u0, eu)) k = 3;
        if (k < 0 || have[k]) return false;
        const bool level = k % 2 == 0;
        const double first = level ? p.X() : p.Y(), last = level ? q.X() : q.Y(), lo = level ? u0 : v0, hi = level ? u1 : v1, e = level ? eu : ev;
        one.forward = last > first;
        if (!on(one.forward ? first : last, lo, e) || !on(one.forward ? last : first, hi, e)) return false;
        // All of it on that side, and never back.
        double before = first;
        for (int i = 1; i <= 16; i++) {
            const gp_Pnt2d m = one.c->Value(one.a + (one.b - one.a) * i / 16);
            const double way = level ? m.X() : m.Y();
            if (!on(level ? m.Y() : m.X(), k == 0 ? v0 : k == 2 ? v1 : k == 1 ? u1 : u0, 10.0 * (level ? ev : eu))) return false;
            if (one.forward ? way <= before : way >= before) return false;
            before = way;
        }
        sides[k] = one;
        have[k] = true;
    }
    if (uses != 4) return false;
    // How far a chord may be off: by the size of the face, but not so much
    // that a thin one is bent.
    double off = linear;
    if (relative) {
        Bnd_Box box;
        TightBox tight;
        for (const Border& b : sides) tight.edge(b.edge);
        double size = 0.0;
        for (int k = 0; k < 3; k++) size = std::max(size, tight.hi[k] - tight.lo[k]);
        const auto length = [&](bool along_u) {
            double l = 0.0;
            gp_Pnt last;
            for (int i = 0; i <= 24; i++) {
                const double f = i / 24.0;
                const gp_Pnt p = along_u ? s.Value(u0 + (u1 - u0) * f, (v0 + v1) / 2) : s.Value((u0 + u1) / 2, v0 + (v1 - v0) * f);
                if (i > 0) l += p.Distance(last);
                last = p;
            }
            return l;
        };
        // (Half of it: the top of a bulge may be midway between two lines.)
        off = std::min(linear * size / 2.0, 0.02 * std::min(length(true), length(false)));
    }
    off = std::max(off, 1e-6);
    const std::vector<double> us = places_along(s, true, u0, u1, v0, v1, angular, off), vs = places_along(s, false, v0, v1, u0, u1, angular, off);
    if (us.empty() || vs.empty() || us.size() * vs.size() > 4000000) return false;
    const int nu = static_cast<int>(us.size()) - 1, nv = static_cast<int>(vs.size()) - 1;

    // (The place of the face: its surface may have one of its own as well,
    // which the triangles do not get.)
    const TopLoc_Location at = face.Location();
    const gp_Trsf back = at.Transformation().Inverted();
    std::vector<gp_Pnt> points;
    std::vector<gp_Pnt2d> uvs;
    const auto add = [&](const gp_Pnt& p, const gp_Pnt2d& uv) {
        points.push_back(p.Transformed(back));
        uvs.push_back(uv);
        return static_cast<int>(points.size());
    };
    // The corners: 0 at the least of both, then round by the most u.
    const double cu[4] = {u0, u1, u1, u0}, cv[4] = {v0, v0, v1, v1};
    const auto vertex = [](const Border& b, bool end) { return BRep_Tool::Pnt(end == b.forward ? TopExp::LastVertex(b.edge) : TopExp::FirstVertex(b.edge)); };
    int corner[4];
    corner[0] = add(vertex(sides[0], false), gp_Pnt2d(cu[0], cv[0]));
    corner[1] = add(vertex(sides[0], true), gp_Pnt2d(cu[1], cv[1]));
    corner[2] = add(vertex(sides[2], true), gp_Pnt2d(cu[2], cv[2]));
    corner[3] = add(vertex(sides[2], false), gp_Pnt2d(cu[3], cv[3]));
    for (int k = 0; k < 4; k++) {
        Border& b = sides[k];
        b.at = places_taken(b.edge);
        if (b.at.empty() || std::abs(b.at.front() - b.a) > 1e-6 * (b.b - b.a) || std::abs(b.at.back() - b.b) > 1e-6 * (b.b - b.a)) {
            b.at.clear();
            // Two sides of one seam get the same places: those of the first.
            for (int j = 0; j < k; j++) if (sides[j].edge.IsSame(b.edge)) b.at = sides[j].at;
        }
        if (b.at.empty()) {
            const std::vector<double>& w = k % 2 == 0 ? us : vs;
            const double lo = w.front(), hi = w.back();
            for (const double x : w) {
                const double f = (x - lo) / (hi - lo);
                b.at.push_back(b.a + (b.b - b.a) * (b.forward ? f : 1.0 - f));
            }
            std::sort(b.at.begin(), b.at.end());
        }
        const int from = corner[k == 0 || k == 3 ? 0 : k == 1 ? 1 : 3], to = corner[k == 0 ? 1 : k == 3 ? 3 : 2];
        const BRepAdaptor_Curve c(b.edge);
        const int n = static_cast<int>(b.at.size());
        b.nodes.resize(n);
        for (int i = 0; i < n; i++) {
            if (i == 0) b.nodes[i] = b.forward ? from : to;
            else if (i == n - 1) b.nodes[i] = b.forward ? to : from;
            else b.nodes[i] = add(c.Value(b.at[i]), b.c->Value(b.at[i]));
        }
    }
    const int first = static_cast<int>(points.size()) + 1;
    for (int j = 1; j < nv; j++) for (int i = 1; i < nu; i++) add(s.Value(us[i], vs[j]), gp_Pnt2d(us[i], vs[j]));
    const auto inner = [&](int i, int j) { return first + (j - 1) * (nu - 1) + i - 1; };

    std::vector<Poly_Triangle> tris;
    const auto put = [&](int a, int b, int c) { if (a != b && b != c && a != c) tris.push_back(Poly_Triangle(a, b, c)); };
    for (int j = 1; j + 1 < nv; j++) {
        for (int i = 1; i + 1 < nu; i++) {
            put(inner(i, j), inner(i + 1, j), inner(i + 1, j + 1));
            put(inner(i, j), inner(i + 1, j + 1), inner(i, j + 1));
        }
    }
    // Between each side and the line of points next to it, by how far along
    // both are.
    for (int k = 0; k < 4; k++) {
        const Border& b = sides[k];
        std::vector<int> outer = b.nodes, line;
        if (!b.forward) std::reverse(outer.begin(), outer.end());
        if (k % 2 == 0) for (int i = 1; i < nu; i++) line.push_back(inner(i, k == 0 ? 1 : nv - 1));
        else for (int j = 1; j < nv; j++) line.push_back(inner(k == 3 ? 1 : nu - 1, j));
        const auto along = [&](int n) { return k % 2 == 0 ? uvs[n - 1].X() : uvs[n - 1].Y(); };
        const bool left = k == 0 || k == 1;
        size_t o = 0, l = 0;
        while (o + 1 < outer.size() || l + 1 < line.size()) {
            const bool on_outer = l + 1 >= line.size() || (o + 1 < outer.size() && along(outer[o]) + along(outer[o + 1]) <= along(line[l]) + along(line[l + 1]));
            if (on_outer) {
                if (left) put(outer[o], outer[o + 1], line[l]);
                else put(outer[o + 1], outer[o], line[l]);
                o++;
            } else {
                if (left) put(line[l + 1], line[l], outer[o]);
                else put(line[l], line[l + 1], outer[o]);
                l++;
            }
        }
    }
    Handle(Poly_Triangulation) t = new Poly_Triangulation(static_cast<int>(points.size()), static_cast<int>(tris.size()), true);
    for (size_t i = 0; i < points.size(); i++) {
        t->SetNode(static_cast<int>(i) + 1, points[i]);
        t->SetUVNode(static_cast<int>(i) + 1, uvs[i]);
    }
    for (size_t i = 0; i < tris.size(); i++) t->SetTriangle(static_cast<int>(i) + 1, tris[i]);
    t->Deflection(off);
    BRep_Builder builder;
    builder.UpdateFace(given, t);
    // A bent one may stray from it between the lines that were looked at.
    if (strays(given, angular)) {
        builder.UpdateFace(given, Handle(Poly_Triangulation)());
        return false;
    }
    const auto polygon = [&](const Border& b) {
        Handle(Poly_PolygonOnTriangulation) line = new Poly_PolygonOnTriangulation(static_cast<int>(b.nodes.size()), true);
        for (size_t i = 0; i < b.nodes.size(); i++) {
            line->SetNode(static_cast<int>(i) + 1, b.nodes[i]);
            line->SetParameter(static_cast<int>(i) + 1, b.at[i]);
        }
        line->Deflection(off);
        return line;
    };
    for (int k = 0; k < 4; k++) {
        int twin = -1;
        for (int j = 0; j < 4; j++) if (j != k && sides[j].edge.IsSame(sides[k].edge)) twin = j;
        if (twin < 0) builder.UpdateEdge(sides[k].edge, polygon(sides[k]), t, at);
        else if (sides[k].edge.Orientation() == TopAbs_FORWARD) builder.UpdateEdge(sides[k].edge, polygon(sides[k]), polygon(sides[twin]), t, at);
    }
    return true;
}

// Extruded faces are straight one way, so that their edges give the triangles
// (LadderRange). Looking for places inside that are off takes seconds where
// splines are extruded: that is done for the other faces, which are meshed
// first, and for an extruded one whose triangles stray from it.
// Flat faces with many holes come last, by a triangulation that sweeps over
// the points: adding them one by one takes seconds with 400 holes.
bool mesh_all(const TopoDS_Shape& shape, double linear, double angular, bool relative, bool parallel) {
    const int many = 24;
    std::vector<TopoDS_Face> free;
    TopoDS_Compound others, straight, holed;
    BRep_Builder builder;
    builder.MakeCompound(others);
    builder.MakeCompound(straight);
    builder.MakeCompound(holed);
    bool any = false, rest = false, holes = false, rings = false;
    TopLoc_Location kept;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face& face = TopoDS::Face(x.Current());
        const GeomAbs_SurfaceType type = BRepAdaptor_Surface(face, false).GetType();
        if (type == GeomAbs_SurfaceOfExtrusion) {
            builder.Add(straight, face);
            any = true;
        } else if (type == GeomAbs_Plane && wires_of(face) > many) {
            builder.Add(holed, face);
            holes = true;
        } else if (type == GeomAbs_Torus && (!BRep_Tool::Triangulation(face, kept).IsNull() || ring_mesh(face, linear, angular, relative))) {
            rings = true;
        } else if (type == GeomAbs_BSplineSurface && BRep_Tool::Triangulation(face, kept).IsNull()) {
            free.push_back(face);
        } else {
            builder.Add(others, face);
            rest = true;
        }
    }
    IMeshTools_Parameters p;
    p.Deflection = linear;
    p.Angle = angular;
    p.Relative = relative;
    p.InParallel = parallel;
    if (!any && !holes && !rings && free.empty()) return BRepMesh_IncrementalMesh(shape, p).IsDone();
    if (rest && !BRepMesh_IncrementalMesh(others, p).IsDone()) return false;
    // After those beside them, whose points they take.
    TopoDS_Compound odd;
    builder.MakeCompound(odd);
    rest = false;
    for (const TopoDS_Face& face : free) {
        // (One face may be there twice.)
        if (!BRep_Tool::Triangulation(face, kept).IsNull() || grid_mesh(face, linear, angular, relative)) continue;
        builder.Add(odd, face);
        rest = true;
    }
    if (rest && !BRepMesh_IncrementalMesh(odd, p).IsDone()) return false;
    if (any) {
        IMeshTools_Parameters q = p;
        q.ControlSurfaceDeflection = false;
        q.DeflectionInterior = linear * 1000.0;
        q.AngleInterior = 1.5;
        BRepMesh_IncrementalMesh ladder;
        ladder.SetShape(straight);
        ladder.ChangeParameters() = q;
        Handle(IMeshTools_Context) with = new BRepMesh_Context(q.MeshAlgo);
        with->SetFaceDiscret(new BRepMesh_FaceDiscret(new LadderFactory));
        ladder.Perform(with);
        TopoDS_Compound off;
        builder.MakeCompound(off);
        bool again = false;
        for (TopExp_Explorer x(straight, TopAbs_FACE); x.More(); x.Next()) {
            const TopoDS_Face& face = TopoDS::Face(x.Current());
            if (!strays(face, angular)) continue;
            BRepTools::Clean(face);
            builder.Add(off, face);
            again = true;
        }
        if (again && !BRepMesh_IncrementalMesh(off, p).IsDone()) return false;
    }
    if (!holes) return true;
    IMeshTools_Parameters q = p;
    q.MeshAlgo = IMeshTools_MeshAlgoType_Delabella;
    BRepMesh_IncrementalMesh sweep(holed, q);
    // With every point on its border, a flat face with h holes and n points
    // has n + 2h - 2 triangles. Any other number: the usual way instead.
    bool again = !sweep.IsDone();
    for (TopExp_Explorer x(holed, TopAbs_FACE); x.More(); x.Next()) {
        const TopoDS_Face& face = TopoDS::Face(x.Current());
        TopLoc_Location at;
        const Handle(Poly_Triangulation)& t = BRep_Tool::Triangulation(face, at);
        if (!t.IsNull() && t->NbTriangles() == t->NbNodes() + 2 * (wires_of(face) - 1) - 2) continue;
        BRepTools::Clean(face);
        again = true;
    }
    return !again || BRepMesh_IncrementalMesh(holed, p).IsDone();
}

// Mendy CAD: a face whose triangulation was kept, but one of whose edges an
// operation changed (a fillet trims the edges it meets), would show the old
// triangles and leave the edge's polygon wrong (BRepCheck finds the body
// unsound): its triangulation is dropped, to be made again.
// The polygons of an edge on `tri` (on any triangulation: null).
static void forget_polygons(const TopoDS_Edge& edge, const Poly_Triangulation* tri) {
    Handle(BRep_TEdge) te = Handle(BRep_TEdge)::DownCast(edge.TShape());
    if (te.IsNull()) return;
    auto& reps = te->ChangeCurves();
    for (std::remove_reference_t<decltype(reps)>::Iterator it(reps); it.More();) {
        const Handle(BRep_CurveRepresentation)& r = it.Value();
        if (r->IsPolygonOnTriangulation() && (tri == nullptr || r->Triangulation().get() == tri)) reps.Remove(it);
        else it.Next();
    }
}

void drop_stale(const TopoDS_Shape& shape) {
    TopTools_IndexedDataMapOfShapeListOfShape faces;
    TopExp::MapShapesAndAncestors(shape, TopAbs_EDGE, TopAbs_FACE, faces);
    std::vector<TopoDS_Face> stale;
    for (int i = 1; i <= faces.Extent(); ++i) {
        const TopoDS_Edge& edge = TopoDS::Edge(faces.FindKey(i));
        if (BRep_Tool::Degenerated(edge)) continue;
        bool bad = false, any = false;
        for (const TopoDS_Shape& f : faces.FindFromIndex(i)) {
            TopLoc_Location loc;
            const Handle(Poly_Triangulation)& tri = BRep_Tool::Triangulation(TopoDS::Face(f), loc);
            if (tri.IsNull()) continue;
            any = true;
            if (BRep_Tool::PolygonOnTriangulation(edge, tri, loc).IsNull()) bad = true;
        }
        if (!any) continue;
        if (!bad) {
            BRepCheck_Edge check(edge);
            bad = check.CheckPolygonOnTriangulation(edge) != BRepCheck_NoError;
        }
        if (!bad) continue;
        // Its polygons, whatever triangulation they were on.
        forget_polygons(edge, nullptr);
        for (const TopoDS_Shape& f : faces.FindFromIndex(i)) stale.push_back(TopoDS::Face(f));
    }
    BRep_Builder builder;
    for (const TopoDS_Face& f : stale) {
        TopLoc_Location loc;
        const Handle(Poly_Triangulation) tri = BRep_Tool::Triangulation(f, loc);
        if (tri.IsNull()) continue;
        for (TopExp_Explorer e(f, TopAbs_EDGE); e.More(); e.Next()) forget_polygons(TopoDS::Edge(e.Current()), tri.get());
        builder.UpdateFace(f, Handle(Poly_Triangulation)());
    }
}

// Mendy CAD: what the triangles of a face were made with is noted on them (as
// their angle, and as their least size the deflection that was asked for,
// below zero where it is not relative). BRepMesh alone keeps triangles that
// are finer than asked: a body to be shown coarser would stay as it is.
static double asked(double linear, bool relative) {
    return relative ? linear : -linear;
}

static bool made_otherwise(const TopoDS_Shape& shape, double linear, double angular, bool relative) {
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        TopLoc_Location loc;
        const Handle(Poly_Triangulation)& t = BRep_Tool::Triangulation(TopoDS::Face(x.Current()), loc);
        if (t.IsNull() || t->Parameters().IsNull()) continue;
        if (t->Parameters()->Angle() != angular || t->Parameters()->MinSize() != asked(linear, relative)) return true;
    }
    return false;
}

static void note_made(const TopoDS_Shape& shape, double linear, double angular, bool relative) {
    Handle(Poly_TriangulationParameters) how;
    for (TopExp_Explorer x(shape, TopAbs_FACE); x.More(); x.Next()) {
        TopLoc_Location loc;
        const Handle(Poly_Triangulation)& t = BRep_Tool::Triangulation(TopoDS::Face(x.Current()), loc);
        if (t.IsNull()) continue;
        if (how.IsNull()) how = new Poly_TriangulationParameters(-1.0, angular, asked(linear, relative));
        t->Parameters(how);
    }
}

// keep: 0 meshes afresh and drops the triangulation after (exports get the
// same mesh whatever was shown); 1 keeps it on the faces, so that faces a
// later body shares (a boolean leaves the faces it does not touch as they
// are) are not meshed again; 2 meshes afresh and keeps it (the display's
// tolerances changed).
static MeshData mesh_compound(TopoDS_Compound shape, double linear, double angular, bool relative, uint8_t keep);

MeshData mesh_shape(const std::vector<TopoDS_Solid>& solids, double linear, double angular, bool relative, uint8_t keep) {
    return guarded_or<MeshData>(MeshData{}, [&]() -> MeshData {
    return mesh_compound(compound_of(solids), linear, angular, relative, keep);
    });
}

// Only some faces of a body, their triangles kept on them as for keep 1: a
// preview of what a feature changed need not mesh the whole model.
MeshData mesh_faces(const std::vector<TopoDS_Face>& faces, double linear, double angular, bool relative) {
    return guarded_or<MeshData>(MeshData{}, [&]() -> MeshData {
    BRep_Builder builder;
    TopoDS_Compound compound;
    builder.MakeCompound(compound);
    for (const auto& f : faces) builder.Add(compound, f);
    return mesh_compound(compound, linear, angular, relative, 1);
    });
}

static MeshData mesh_compound(TopoDS_Compound shape, double linear, double angular, bool relative, uint8_t keep) {
    MeshData result;
    result.success = false;
    if (keep != 1 || made_otherwise(shape, linear, angular, relative)) BRepTools::Clean(shape);
    else drop_stale(shape);

    // BRepMesh_IncrementalMesh(shape, linDeflection, isRelative, angDeflection, isInParallel)
    #ifdef __wasm__
    const bool parallel = false;
#else
    const bool parallel = true;
#endif
    if (!mesh_all(shape, linear, angular, relative, parallel)) {
        return result;
    }

    note_made(shape, linear, angular, relative);

    uint32_t global_vertex_offset = 0;

    for (TopExp_Explorer explorer(shape, TopAbs_FACE); explorer.More(); explorer.Next()) {
        TopoDS_Face face = TopoDS::Face(explorer.Current());
        TopLoc_Location location;
        Handle(Poly_Triangulation) triangulation = BRep_Tool::Triangulation(face, location);

        // Nodal normals, taken from the underlying surface (GeomLib::NormEstim at
        // each UV node) rather than averaged from the triangles, so curved faces
        // carry their exact normal. OCCT falls back to averaging adjacent triangle
        // normals at singular nodes (cone apex, sphere pole) and on faces without
        // UV nodes. NOT Poly_Triangulation::ComputeNormals, which only averages
        // triangle normals and would throw the surface away.
        //
        // Safe on a null handle, and every other path allocates the array, so the
        // guard below rejects exactly the faces with nothing to emit: no
        // triangulation at all, or a triangulation with no nodes.
        // A triangulation kept from before has them already.
        if (triangulation.IsNull() || !triangulation->HasNormals()) {
            BRepLib_ToolTriangulatedShape::ComputeNormals(face, triangulation);
        }
        if (triangulation.IsNull() || !triangulation->HasNormals()) {
            continue;
        }

        int nb_nodes = triangulation->NbNodes();
        int nb_triangles = triangulation->NbTriangles();

        // Shared by the nodal normals and the index winding below.
        bool reversed = (face.Orientation() == TopAbs_REVERSED);

        // Position and normal of every node in one pass.
        for (int i = 1; i <= nb_nodes; i++) {
            gp_Pnt p = triangulation->Node(i);
            p.Transform(location.Transformation());
            result.vertices.push_back(p.X());
            result.vertices.push_back(p.Y());
            result.vertices.push_back(p.Z());

            // ComputeNormals ignores face orientation and works in the
            // triangulation's local frame, so apply the location and the REVERSED
            // flip here — the same rule the index winding below uses.
            gp_Dir n = triangulation->Normal(i);
            n.Transform(location.Transformation());
            if (reversed) n.Reverse();
            result.normals.push_back(n.X());
            result.normals.push_back(n.Y());
            result.normals.push_back(n.Z());
        }

        // Indices
        uint64_t face_id = reinterpret_cast<uint64_t>(face.TShape().get());
        for (int i = 1; i <= nb_triangles; i++) {
            const Poly_Triangle& tri = triangulation->Triangle(i);

            int n1, n2, n3;
            tri.Get(n1, n2, n3);

            // OCC indices are 1-based, convert to 0-based + global offset
            if (reversed) {
                result.indices.push_back(global_vertex_offset + n1 - 1);
                result.indices.push_back(global_vertex_offset + n3 - 1);
                result.indices.push_back(global_vertex_offset + n2 - 1);
            } else {
                result.indices.push_back(global_vertex_offset + n1 - 1);
                result.indices.push_back(global_vertex_offset + n2 - 1);
                result.indices.push_back(global_vertex_offset + n3 - 1);
            }
            result.face_tshape_ids.push_back(face_id);
        }

        global_vertex_offset += nb_nodes;
    }

    // BRepMesh stores its triangulation in the caller's faces; dropped unless kept.
    if (keep == 0) BRepTools::Clean(shape);
    result.success = true;
    return result;
}

// ==================== Topology enumeration ====================

std::unique_ptr<std::vector<TopoDS_Edge>> solid_edges(const TopoDS_Solid& shape) {
    // TopExp_Explorer visits shared edges once per adjacent face.
    // NCollection_IndexedMap collapses those into unique edges.
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> edgeMap;
    TopExp::MapShapes(shape, TopAbs_EDGE, edgeMap);
    auto out = std::make_unique<std::vector<TopoDS_Edge>>();
    out->reserve(edgeMap.Extent());
    for (int i = 1; i <= edgeMap.Extent(); i++) {
        out->push_back(TopoDS::Edge(edgeMap(i)));
    }
    return out;
}

std::unique_ptr<std::vector<TopoDS_Face>> solid_faces(const TopoDS_Solid& shape) {
    // Faces in a valid shape are already unique under TopExp_Explorer.
    auto out = std::make_unique<std::vector<TopoDS_Face>>();
    for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
        out->push_back(TopoDS::Face(ex.Current()));
    }
    return out;
}

std::unique_ptr<std::vector<TopoDS_Edge>> face_edges(const TopoDS_Face& face) {
    // A face's outer wire and (optional) inner wires can share edges; collapse
    // them into unique edges with the same IndexedMap trick used in solid_edges.
    NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher> edgeMap;
    TopExp::MapShapes(face, TopAbs_EDGE, edgeMap);
    auto out = std::make_unique<std::vector<TopoDS_Edge>>();
    out->reserve(edgeMap.Extent());
    for (int i = 1; i <= edgeMap.Extent(); i++) {
        out->push_back(TopoDS::Edge(edgeMap(i)));
    }
    return out;
}

std::unique_ptr<TopoDS_Solid> clone_solid_handle(const TopoDS_Solid& solid) {
    return std::make_unique<TopoDS_Solid>(solid);
}

std::unique_ptr<TopoDS_Edge> clone_edge_handle(const TopoDS_Edge& edge) {
    return std::make_unique<TopoDS_Edge>(edge);
}

std::unique_ptr<TopoDS_Face> clone_face_handle(const TopoDS_Face& face) {
    return std::make_unique<TopoDS_Face>(face);
}

// ==================== Face Methods ====================

uint64_t face_tshape_id(const TopoDS_Face& face) {
    return reinterpret_cast<uint64_t>(face.TShape().get());
}

// The same face and where it is (its TShape and its Location, as IsSame
// compares them; not its orientation).
uint64_t solid_tshape_id(const TopoDS_Solid& shape) {
    return reinterpret_cast<uint64_t>(shape.TShape().get());
}

uint64_t edge_tshape_id(const TopoDS_Edge& edge) {
    return reinterpret_cast<uint64_t>(edge.TShape().get());
}

double face_surface_area(const TopoDS_Face& face) {
    return guarded_or<double>(0.0, [&]() -> double {
    GProp_GProps props;
    BRepGProp::SurfaceProperties(face, props);
    return props.Mass();
    });
}

uint32_t face_surface(const TopoDS_Face& face,
    double& ox, double& oy, double& oz,
    double& zx, double& zy, double& zz,
    double& xx, double& xy, double& xz,
    double& p1, double& p2)
{
    uint32_t kind = 0;
    gp_Ax3 pos;
    p1 = 0.0; p2 = 0.0;
    try {
        BRepAdaptor_Surface surf(face);
        switch (surf.GetType()) {
            case GeomAbs_Plane: {
                kind = 1; pos = surf.Plane().Position();
                break;
            }
            case GeomAbs_Cylinder: {
                const gp_Cylinder cyl = surf.Cylinder();
                kind = 2; pos = cyl.Position(); p1 = cyl.Radius();
                break;
            }
            case GeomAbs_Cone: {
                const gp_Cone cone = surf.Cone();
                kind = 3; pos = cone.Position();
                p1 = cone.RefRadius(); p2 = cone.SemiAngle();
                break;
            }
            case GeomAbs_Sphere: {
                const gp_Sphere sph = surf.Sphere();
                kind = 4; pos = sph.Position(); p1 = sph.Radius();
                break;
            }
            case GeomAbs_Torus: {
                const gp_Torus tor = surf.Torus();
                kind = 5; pos = tor.Position();
                p1 = tor.MajorRadius(); p2 = tor.MinorRadius();
                break;
            }
            default: break;
        }
    } catch (const Standard_Failure&) {
        return 0;
    }
    const gp_Pnt origin = pos.Location();
    const gp_Dir axis = pos.Direction();
    gp_Dir x = pos.XDirection();
    // Normalise a mirrored placement, so axis x X is always its Y direction.
    if (!pos.Direct()) x.Reverse();
    ox = origin.X(); oy = origin.Y(); oz = origin.Z();
    zx = axis.X(); zy = axis.Y(); zz = axis.Z();
    xx = x.X(); xy = x.Y(); xz = x.Z();
    return kind;
}

void face_center_of_mass(const TopoDS_Face& face,
    double& x, double& y, double& z)
{
    guarded_void([&] {
    GProp_GProps props;
    BRepGProp::SurfaceProperties(face, props);
    gp_Pnt center = props.CentreOfMass();
    x = center.X(); y = center.Y(); z = center.Z();
    });
}

bool face_project_point(const TopoDS_Face& face,
    double px, double py, double pz,
    double& cpx, double& cpy, double& cpz,
    double& nx, double& ny, double& nz)
{
    return guarded_or<bool>(false, [&]() -> bool {
    // Default normal = zero. Returned when BRepLProp can't define a normal
    // at the closest hit (e.g. degenerate surface point or zero first
    // derivative). Caller can detect via `normal.length() == 0`.
    nx = 0.0; ny = 0.0; nz = 0.0;

    try {
        const gp_Pnt target(px, py, pz);
        bool has_uv = false;
        double best_d2 = Precision::Infinite(), bu = 0.0, bv = 0.0;
        gp_Pnt best_p;

        // Orthogonal projections onto the face interior. BRepExtrema_ExtPF
        // respects the trim: it keeps only extrema classified inside the face.
        TopoDS_Vertex vert = BRepBuilderAPI_MakeVertex(target);
        BRepExtrema_ExtPF ext(vert, face);
        if (ext.IsDone()) {
            for (int i = 1; i <= ext.NbExt(); ++i) {
                const double d2 = ext.SquareDistance(i);
                if (d2 >= best_d2) continue;
                best_d2 = d2;
                best_p = ext.Point(i);
                ext.Parameter(i, bu, bv);
                has_uv = true;
            }
        }

        // Nearest points on the boundary wires. An interior extremum can be
        // farther than the boundary (a 270° cylindrical face keeps only the far
        // wall), and outside the trim there is no interior extremum at all, so
        // both sets must be compared rather than one used as a fallback.
        for (TopExp_Explorer it(face, TopAbs_EDGE); it.More(); it.Next()) {
            const TopoDS_Edge& edge = TopoDS::Edge(it.Current());
            BRepAdaptor_Curve curve(edge);
            const double first = curve.FirstParameter();
            const double last = curve.LastParameter();
            Extrema_ExtPC extrema(target, curve, first, last);
            double u = first;
            if (extrema.IsDone() && extrema.NbExt() > 0) {
                int k = 1;
                for (int i = 2; i <= extrema.NbExt(); ++i) {
                    if (extrema.SquareDistance(i) < extrema.SquareDistance(k)) k = i;
                }
                u = extrema.Point(k).Parameter();
            }
            // The endpoints are candidates too: an interior extremum of the
            // curve can be farther than either end.
            double pf = 0.0, pl = 0.0;
            Handle(Geom2d_Curve) pcurve = BRep_Tool::CurveOnSurface(edge, face, pf, pl);
            for (const double t : {u, first, last}) {
                const gp_Pnt p = curve.Value(t);
                const double d2 = target.SquareDistance(p);
                if (d2 >= best_d2) continue;
                best_d2 = d2;
                best_p = p;
                // The edge shares its parameter with its pcurve, so the same t
                // gives the (u, v) the normal needs.
                has_uv = !pcurve.IsNull();
                if (has_uv) {
                    const gp_Pnt2d uv = pcurve->Value(t);
                    bu = uv.X();
                    bv = uv.Y();
                }
            }
        }

        if (Precision::IsInfinite(best_d2)) return false;  // no interior extremum and no boundary
        cpx = best_p.X();
        cpy = best_p.Y();
        cpz = best_p.Z();
        if (!has_uv) return true;  // cp valid, normal stays 0.

        BRepAdaptor_Surface surf(face);
        BRepLProp_SLProps props(surf, bu, bv, /*derivOrder=*/1, Precision::Confusion());
        if (!props.IsNormalDefined()) return true;  // cp valid, normal stays 0.

        gp_Dir n = props.Normal();
        // BRepLProp returns the surface-orientation normal; flip when the
        // face is REVERSED in its enclosing shell so the caller always
        // sees an outward-pointing direction.
        if (face.Orientation() == TopAbs_REVERSED) n.Reverse();
        nx = n.X();
        ny = n.Y();
        nz = n.Z();
        return true;
    } catch (const Standard_Failure&) {
        return false;
    }
    });
}

// ==================== Edge Methods ====================

rust::Vec<double> edge_approximation_segments(
    const TopoDS_Edge& edge, double linear, double angular, bool relative)
{
    return guarded_or<rust::Vec<double>>(rust::Vec<double>(), [&]() -> rust::Vec<double> {
    rust::Vec<double> out;
    try {
        // Mirror mesh_shape's relative semantics: when relative, scale the chord
        // by the edge's bounding-box max dimension (OCCT BRepMesh convention).
        double eff_chord = linear;
        if (relative) {
            Bnd_Box box;
            BRepBndLib::Add(edge, box, false);
            if (!box.IsVoid()) {
                double xmin, ymin, zmin, xmax, ymax, zmax;
                box.Get(xmin, ymin, zmin, xmax, ymax, zmax);
                eff_chord = linear * std::max(xmax - xmin, std::max(ymax - ymin, zmax - zmin));
            }
        }
        BRepAdaptor_Curve curve(edge);
        GCPnts_TangentialDeflection approx(curve, angular, eff_chord);

        int nb_points = approx.NbPoints();
        for (int i = 1; i <= nb_points; i++) {
            gp_Pnt p = approx.Value(i);
            out.push_back(p.X());
            out.push_back(p.Y());
            out.push_back(p.Z());
        }
    } catch (const Standard_Failure&) {
        out.clear();
    }
    return out;
    });
}

std::unique_ptr<TopoDS_Edge> make_helix_edge(
    double ax, double ay, double az,
    double xrx, double xry, double xrz,
    double radius, double pitch, double height)
{
    if (radius < Precision::Confusion()) throw std::runtime_error("radius must be positive");
    if (pitch < Precision::Confusion()) throw std::runtime_error("pitch must be positive");
    if (height < Precision::Confusion()) throw std::runtime_error("height must be positive");

    // Build a deterministic local frame: the cylinder's local +X is the
    // user-supplied x_ref (orthogonalized against axis by gp_Ax2). The
    // helix then starts at (radius, 0, 0) in this frame, which is
    // origin + radius * normalize(x_ref ⊥ axis) in world coordinates.
    gp_Dir axis_dir(ax, ay, az);
    gp_Dir x_ref(xrx, xry, xrz);
    if (axis_dir.IsParallel(x_ref, Precision::Angular())) throw std::runtime_error("x_ref is parallel to the axis");
    gp_Ax2 ax2(gp_Pnt(0.0, 0.0, 0.0), axis_dir, x_ref);
    Handle(Geom_CylindricalSurface) cylinder =
        new Geom_CylindricalSurface(ax2, radius);

    double turns = height / pitch;
    double total_angle = turns * 2.0 * M_PI;
    gp_Pnt2d line_origin(0.0, 0.0);
    gp_Dir2d line_dir(total_angle, height);
    Handle(Geom2d_Line) line2d = new Geom2d_Line(line_origin, line_dir);

    double param_end = std::sqrt(total_angle * total_angle + height * height);

    BRepBuilderAPI_MakeEdge edgeMaker(line2d, cylinder, 0.0, param_end);
    if (!edgeMaker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeEdge did not complete");
    TopoDS_Edge edge = edgeMaker.Edge();
    BRepLib::BuildCurve3d(edge);
    return std::make_unique<TopoDS_Edge>(edge);
}

std::unique_ptr<std::vector<TopoDS_Edge>> make_polygon_edges(rust::Slice<const double> coords) {
    if (coords.size() < 9 || coords.size() % 3 != 0) throw std::runtime_error("need at least 3 points");
    BRepBuilderAPI_MakePolygon poly;
    for (size_t i = 0; i + 2 < coords.size(); i += 3) {
        poly.Add(gp_Pnt(coords[i], coords[i + 1], coords[i + 2]));
    }
    poly.Close();
    if (!poly.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakePolygon did not complete");
    auto out = std::make_unique<std::vector<TopoDS_Edge>>();
    for (TopExp_Explorer ex(poly.Wire(), TopAbs_EDGE); ex.More(); ex.Next()) {
        out->push_back(TopoDS::Edge(ex.Current()));
    }
    return out;
}

std::unique_ptr<TopoDS_Edge> make_circle_edge(
    double ax, double ay, double az, double radius)
{
    if (radius < Precision::Confusion()) throw std::runtime_error("radius must be positive");
    gp_Dir axis_dir(ax, ay, az);
    // Single-arg gp_Ax2(origin, N): OCCT picks an arbitrary X direction
    // orthogonal to the normal. The circle's parametric start is then at
    // (radius, 0, 0) in that implicit local frame. Callers that need a
    // specific start direction should rotate the result into place.
    gp_Ax2 ax2(gp_Pnt(0.0, 0.0, 0.0), axis_dir);
    gp_Circ circ(ax2, radius);
    BRepBuilderAPI_MakeEdge edgeMaker(circ);
    if (!edgeMaker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeEdge did not complete");
    return std::make_unique<TopoDS_Edge>(edgeMaker.Edge());
}

std::unique_ptr<TopoDS_Edge> make_line_edge(
    double ax, double ay, double az,
    double bx, double by, double bz)
{
    gp_Pnt a(ax, ay, az);
    gp_Pnt b(bx, by, bz);
    if (a.Distance(b) < Precision::Confusion()) throw std::runtime_error("zero-length segment");
    BRepBuilderAPI_MakeEdge edgeMaker(a, b);
    if (!edgeMaker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeEdge did not complete");
    return std::make_unique<TopoDS_Edge>(edgeMaker.Edge());
}

std::unique_ptr<TopoDS_Edge> make_arc_edge(
    double sx, double sy, double sz,
    double mx, double my, double mz,
    double ex, double ey, double ez)
{
    gp_Pnt p_start(sx, sy, sz);
    gp_Pnt p_mid(mx, my, mz);
    gp_Pnt p_end(ex, ey, ez);
    // false: do not wrap around; the arc goes from start through
    // mid to end on the unique circle defined by those three points.
    GC_MakeArcOfCircle maker(p_start, p_mid, p_end);
    if (!maker.IsDone()) throw std::runtime_error("GC_MakeArcOfCircle did not complete (collinear or coincident points)");
    BRepBuilderAPI_MakeEdge edgeMaker(maker.Value());
    if (!edgeMaker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeEdge did not complete");
    return std::make_unique<TopoDS_Edge>(edgeMaker.Edge());
}

// Cubic B-spline edge interpolating the given data points.
//
// `coords` is a flat array of xyz triples (length must be a multiple of 3
// and ≥ 6). Each (x, y, z) triple is one interpolation target — the
// resulting curve passes through every input point.
//
// `end_kind` selects the end-condition variant of `BSplineEnd`:
//   0 = Periodic — wraps around with C² continuity. Periodic is encoded
//       in the basis; the caller must NOT duplicate the first point at
//       the end. Needs ≥ 3 points (Rust side validates).
//   1 = NotAKnot — open curve, OCCT default end condition (the boundary
//       cubic is fit to 3 data points instead of being constrained by
//       an artificial derivative). Needs ≥ 2 points.
//   2 = Clamped — open curve with explicit start/end tangent vectors
//       passed in (sx, sy, sz) and (ex, ey, ez). Needs ≥ 2 points.
//
// For end_kind 0 and 1, the tangent arguments are ignored.
//
// Returns null on any failure (out-of-range end_kind, OCCT internal
// failure, degenerate point distribution).
std::unique_ptr<TopoDS_Edge> make_bspline_edge(
    rust::Slice<const double> coords,
    uint32_t end_kind,
    double sx, double sy, double sz,
    double ex, double ey, double ez)
{
    if (coords.size() < 6 || coords.size() % 3 != 0) throw std::runtime_error("need at least 2 points");
    // Local alias: `Handle(NCollection_HArray1<gp_Pnt>)` は Handle マクロが
    // template 内のカンマで引数を分割してしまうので、using alias を噛ませて
    // 単一トークン化する(コミット a72e330 で deprecated 型に戻した時の回避策)。
    using HPntArray = NCollection_HArray1<gp_Pnt>;
    const int n = static_cast<int>(coords.size() / 3);
    Handle(HPntArray) pts = new HPntArray(1, n);
    for (int i = 0; i < n; ++i) {
        pts->SetValue(i + 1, gp_Pnt(coords[i * 3], coords[i * 3 + 1], coords[i * 3 + 2]));
    }

    const bool periodic = (end_kind == 0) ? true : false;
    GeomAPI_Interpolate interp(pts, periodic, Precision::Confusion());

    if (end_kind == 2) {
        // Clamped: load explicit start and end tangent vectors.
        // Scale = true lets OCCT scale the tangent magnitude
        // by the chord length, which usually gives more intuitive
        // pull strength than the raw vector magnitude.
        gp_Vec start_tan(sx, sy, sz);
        gp_Vec end_tan(ex, ey, ez);
        interp.Load(start_tan, end_tan, true);
    } else if (end_kind != 0 && end_kind != 1) {
        // Unknown end_kind; fail rather than silently picking a default.
        throw std::runtime_error("unknown end kind");
    }

    interp.Perform();
    if (!interp.IsDone()) throw std::runtime_error("GeomAPI_Interpolate did not complete");

    Handle(Geom_BSplineCurve) curve = interp.Curve();
    if (curve.IsNull()) throw std::runtime_error("GeomAPI_Interpolate produced no curve");

    BRepBuilderAPI_MakeEdge edgeMaker(curve);
    if (!edgeMaker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeEdge did not complete");
    return std::make_unique<TopoDS_Edge>(edgeMaker.Edge());
}

void edge_endpoints(const TopoDS_Edge& edge,
    double& sx, double& sy, double& sz,
    double& ex, double& ey, double& ez)
{
    sx = 0.0; sy = 0.0; sz = 0.0;
    ex = 0.0; ey = 0.0; ez = 0.0;
    try {
        BRepAdaptor_Curve curve(edge);
        gp_Pnt start = curve.Value(curve.FirstParameter());
        gp_Pnt end = curve.Value(curve.LastParameter());
        sx = start.X(); sy = start.Y(); sz = start.Z();
        ex = end.X();   ey = end.Y();   ez = end.Z();
    } catch (const Standard_Failure&) {}
}

void edge_tangents(const TopoDS_Edge& edge,
    double& sx, double& sy, double& sz,
    double& ex, double& ey, double& ez)
{
    guarded_void([&] {
    sx = 0.0; sy = 0.0; sz = 0.0;
    ex = 0.0; ey = 0.0; ez = 0.0;
    try {
        BRepAdaptor_Curve curve(edge);
        gp_Pnt p;
        gp_Vec vs, ve;
        curve.D1(curve.FirstParameter(), p, vs);
        curve.D1(curve.LastParameter(), p, ve);
        if (vs.Magnitude() > Precision::Confusion()) {
            vs.Normalize();
            sx = vs.X(); sy = vs.Y(); sz = vs.Z();
        }
        if (ve.Magnitude() > Precision::Confusion()) {
            ve.Normalize();
            ex = ve.X(); ey = ve.Y(); ez = ve.Z();
        }
    } catch (const Standard_Failure&) {}
    });
}

double precision_confusion() {
    return Precision::Confusion();
}

double edge_length(const TopoDS_Edge& edge) {
    return guarded_or<double>(-1.0, [&]() -> double {
    try {
        return GCPnts_AbscissaPoint::Length(BRepAdaptor_Curve(edge), 1e-7);
    } catch (const Standard_Failure&) {
        return -1.0;
    }
    });
}

bool edge_project_point(const TopoDS_Edge& edge,
    double px, double py, double pz,
    double& cpx, double& cpy, double& cpz,
    double& tx, double& ty, double& tz)
{
    return guarded_or<bool>(false, [&]() -> bool {
    cpx = 0.0; cpy = 0.0; cpz = 0.0;
    tx = 0.0; ty = 0.0; tz = 0.0;
    try {
        // BRepAdaptor_Curve は 3D 曲線を持たない縮退エッジ (球の極・円錐の頂点) でも
        // pcurve + サーフェス経由で評価できる。BRep_Tool::Curve を直接引くと null で
        // 落ちるので使わない。ファイル内の他の edge_* 関数もこのアダプタ経由。
        BRepAdaptor_Curve curve(edge);
        const double first = curve.FirstParameter();
        const double last = curve.LastParameter();
        gp_Pnt target(px, py, pz);
        Extrema_ExtPC extrema(target, curve, first, last);
        double u;
        if (extrema.IsDone() && extrema.NbExt() > 0) {
            int best = 1;
            for (int i = 2; i <= extrema.NbExt(); i++) {
                if (extrema.SquareDistance(i) < extrema.SquareDistance(best)) best = i;
            }
            u = extrema.Point(best).Parameter();
        } else {
            // 区間内に極値なし — 距離が単調 (端点の外側にある線分など)。近い端点にクランプ。
            double d_first = target.Distance(curve.Value(first));
            double d_last  = target.Distance(curve.Value(last));
            u = (d_first <= d_last) ? first : last;
        }
        gp_Pnt p;
        gp_Vec v;
        curve.D1(u, p, v);
        cpx = p.X(); cpy = p.Y(); cpz = p.Z();
        if (v.Magnitude() > Precision::Confusion()) {
            v.Normalize();
            tx = v.X(); ty = v.Y(); tz = v.Z();
        }
        return true;
    } catch (const Standard_Failure&) {
        return false;
    }
    });
}

std::unique_ptr<TopoDS_Edge> deep_copy_edge(const TopoDS_Edge& edge) {
    BRepBuilderAPI_Copy copier(edge);
    return std::make_unique<TopoDS_Edge>(TopoDS::Edge(copier.Shape()));
}

// Helper: apply a gp_Trsf to an edge via BRepBuilderAPI_Transform.
// Used for all four edge transforms below.
static std::unique_ptr<TopoDS_Edge> transform_edge_impl(
    const TopoDS_Edge& edge, const gp_Trsf& trsf)
{
    BRepBuilderAPI_Transform transform(edge, trsf, true);
    return std::make_unique<TopoDS_Edge>(TopoDS::Edge(transform.Shape()));
}

std::unique_ptr<TopoDS_Edge> translate_edge(
    const TopoDS_Edge& edge, double tx, double ty, double tz)
{
    gp_Trsf trsf;
    trsf.SetTranslation(gp_Vec(tx, ty, tz));
    return transform_edge_impl(edge, trsf);
}

std::unique_ptr<TopoDS_Edge> rotate_edge(
    const TopoDS_Edge& edge,
    double ox, double oy, double oz,
    double dx, double dy, double dz,
    double angle)
{
    gp_Trsf trsf;
    trsf.SetRotation(gp_Ax1(gp_Pnt(ox, oy, oz), gp_Dir(dx, dy, dz)), angle);
    return transform_edge_impl(edge, trsf);
}

std::unique_ptr<TopoDS_Edge> scale_edge(
    const TopoDS_Edge& edge,
    double cx, double cy, double cz,
    double factor)
{
    gp_Trsf trsf;
    trsf.SetScale(gp_Pnt(cx, cy, cz), factor);
    return transform_edge_impl(edge, trsf);
}

std::unique_ptr<TopoDS_Edge> mirror_edge(
    const TopoDS_Edge& edge,
    double ox, double oy, double oz,
    double nx, double ny, double nz)
{
    gp_Trsf trsf;
    trsf.SetMirror(gp_Ax2(gp_Pnt(ox, oy, oz), gp_Dir(nx, ny, nz)));
    return transform_edge_impl(edge, trsf);
}

std::unique_ptr<std::vector<TopoDS_Edge>> edge_vec_new() {
    return std::make_unique<std::vector<TopoDS_Edge>>();
}


void edge_vec_push(std::vector<TopoDS_Edge>& v, const TopoDS_Edge& e) {
    v.push_back(e);
}

std::unique_ptr<std::vector<TopoDS_Face>> face_vec_new() {
    return std::make_unique<std::vector<TopoDS_Face>>();
}

void face_vec_push(std::vector<TopoDS_Face>& v, const TopoDS_Face& f) {
    v.push_back(f);
}

std::unique_ptr<std::vector<TopoDS_Solid>> shape_vec_new() {
    return std::make_unique<std::vector<TopoDS_Solid>>();
}

void shape_vec_push(std::vector<TopoDS_Solid>& v, const TopoDS_Solid& s) {
    v.push_back(s);
}

std::unique_ptr<TopoDS_Solid> builder_thick_solid(
    const TopoDS_Solid& solid,
    const std::vector<TopoDS_Face>& open_faces,
    double thickness,
    rust::Vec<uint64_t>& out_history)
{
    // Empty open_faces: MakeThickSolidByJoin degenerates to a plain offset
    // shape (no cavity) because it needs at least one removed face to
    // build the first wall W1. Instead, build the solid explicitly as
    // outer_shell + reversed inner_shell so the result is a sealed solid
    // with an internal void (OCCT permits multi-shell solids).
    if (open_faces.empty()) {
        BRepOffsetAPI_MakeOffsetShape offset;
        offset.PerformByJoin(
            solid, thickness,
            /*tolerance=*/ 1.0e-6,
            /*mode=*/ BRepOffset_Skin,
            /*intersection=*/ false,
            /*selfInter=*/ false,
            /*join=*/ GeomAbs_Arc);
        if (!offset.IsDone()) throw std::runtime_error("BRepOffsetAPI_MakeOffsetShape did not complete");
        TopoDS_Shape offset_shape = offset.Shape();

        // A negative thickness shrinks inward, so the original shell stays outer.
        TopoDS_Shell original_shell = TopoDS::Shell(TopoDS_Iterator(solid).Value());
        TopoDS_Shell offset_shell = TopoDS::Shell(TopoDS_Iterator(*to_solid(offset_shape)).Value());
        TopoDS_Shell outer = thickness < 0.0 ? original_shell : offset_shell;
        TopoDS_Shell inner = thickness < 0.0 ? offset_shell : original_shell;

        BRepBuilderAPI_MakeSolid solid_maker(outer);
        solid_maker.Add(TopoDS::Shell(inner.Reversed()));
        if (!solid_maker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeSolid did not complete");
        // Sealed case: original faces are retained as identity; offset walls
        // are Generated (src is an edge) and intentionally absent.
        std::unordered_map<uint64_t, uint64_t> relay;
        relay_from_pair(solid, solid, relay);
        relay_into_history(&relay, nullptr, out_history);
        return std::make_unique<TopoDS_Solid>(solid_maker.Solid());
    }

    NCollection_List<TopoDS_Shape> faces_to_remove;
    for (const auto& f : open_faces) faces_to_remove.Append(f);

    BRepOffsetAPI_MakeThickSolid builder;
    builder.MakeThickSolidByJoin(
        solid, faces_to_remove, thickness,
        /*tolerance=*/ 1.0e-6,
        /*mode=*/ BRepOffset_Skin,
        /*intersection=*/ false,
        /*selfInter=*/ false,
        /*join=*/ GeomAbs_Arc);
    builder.Build();
    if (!builder.IsDone()) throw std::runtime_error("BRepOffsetAPI_MakeThickSolid did not complete");
    // No copy, so relay keys are final faces.
    std::unordered_map<uint64_t, uint64_t> relay;
    relay_from_builder(builder, solid, builder.Shape(), relay, BRepTools_History::TRelationType_Modified);
    relay_into_history(&relay, nullptr, out_history);
    return to_solid(builder.Shape());
}

std::unique_ptr<TopoDS_Solid> builder_fillet(
    const TopoDS_Solid& solid,
    const std::vector<TopoDS_Edge>& edges,
    double radius,
    rust::Vec<uint64_t>& out_history)
{
    if (edges.empty()) {
        // No-op: shallow copy; every face is identity.
        std::unordered_map<uint64_t, uint64_t> relay;
        relay_from_pair(solid, solid, relay);
        relay_into_history(&relay, nullptr, out_history);
        return std::make_unique<TopoDS_Solid>(solid);
    }
    BRepFilletAPI_MakeFillet mk(solid);
    for (const TopoDS_Edge& e : edges) {
        if (e.IsNull()) continue;
        mk.Add(radius, e);
    }
    mk.Build();
    if (!mk.IsDone()) throw std::runtime_error("BRepFilletAPI_MakeFillet did not complete");
    TopoDS_Shape result = mk.Shape();
    if (result.IsNull()) throw std::runtime_error("BRepFilletAPI_MakeFillet produced no shape");
    // MakeFillet can wrap the solid in a compound even if it contains only one solid.
    auto out = to_solid(result);
    // No copy, so relay keys are final faces (identity for untouched).
    std::unordered_map<uint64_t, uint64_t> relay;
    relay_from_builder(mk, solid, result, relay, BRepTools_History::TRelationType_Modified);
    relay_into_history(&relay, nullptr, out_history);
    return out;
}

std::unique_ptr<TopoDS_Solid> builder_chamfer(
    const TopoDS_Solid& solid,
    const std::vector<TopoDS_Edge>& edges,
    double distance,
    rust::Vec<uint64_t>& out_history)
{
    if (edges.empty()) {
        // No-op: shallow copy; every face is identity.
        std::unordered_map<uint64_t, uint64_t> relay;
        relay_from_pair(solid, solid, relay);
        relay_into_history(&relay, nullptr, out_history);
        return std::make_unique<TopoDS_Solid>(solid);
    }
    BRepFilletAPI_MakeChamfer mk(solid);
    for (const TopoDS_Edge& e : edges) {
        if (e.IsNull()) continue;
        mk.Add(distance, e);
    }
    mk.Build();
    if (!mk.IsDone()) throw std::runtime_error("BRepFilletAPI_MakeChamfer did not complete");
    TopoDS_Shape result = mk.Shape();
    if (result.IsNull()) throw std::runtime_error("BRepFilletAPI_MakeChamfer produced no shape");
    // Like MakeFillet, MakeChamfer may wrap the result in a compound even if it contains only one solid.
    auto out = to_solid(result);
    // No copy, so relay keys are final faces (identity for untouched).
    std::unordered_map<uint64_t, uint64_t> relay;
    relay_from_builder(mk, solid, result, relay, BRepTools_History::TRelationType_Modified);
    relay_into_history(&relay, nullptr, out_history);
    return out;
}

// Mendy CAD: a radius at each end of each edge (Multiple Radius and
// Variable Size fillets).
std::unique_ptr<TopoDS_Solid> builder_fillet_radii(
    const TopoDS_Solid& solid,
    const std::vector<TopoDS_Edge>& edges,
    rust::Slice<const double> r1,
    rust::Slice<const double> r2,
    rust::Vec<uint64_t>& out_history)
{
    if (edges.empty() || r1.size() != edges.size() || r2.size() != edges.size()) throw std::runtime_error("one pair of radii for each edge");
    BRepFilletAPI_MakeFillet mk(solid);
    for (size_t i = 0; i < edges.size(); ++i) {
        if (edges[i].IsNull()) continue;
        if (std::abs(r1[i] - r2[i]) < 1e-12) mk.Add(r1[i], edges[i]);
        else mk.Add(r1[i], r2[i], edges[i]);
    }
    mk.Build();
    if (!mk.IsDone()) throw std::runtime_error("BRepFilletAPI_MakeFillet did not complete");
    TopoDS_Shape result = mk.Shape();
    if (result.IsNull()) throw std::runtime_error("BRepFilletAPI_MakeFillet produced no shape");
    auto out = to_solid(result);
    std::unordered_map<uint64_t, uint64_t> relay;
    relay_from_builder(mk, solid, result, relay, BRepTools_History::TRelationType_Modified);
    relay_into_history(&relay, nullptr, out_history);
    return out;
}

// Mendy CAD: chamfers of two distances, or of a distance and an angle
// (radians), the distance measured on the first face of each edge, or with
// `flip` on the second.
std::unique_ptr<TopoDS_Solid> builder_chamfer_two(
    const TopoDS_Solid& solid,
    const std::vector<TopoDS_Edge>& edges,
    double d1,
    double d2,
    bool angle,
    bool flip,
    rust::Vec<uint64_t>& out_history)
{
    if (edges.empty()) throw std::runtime_error("no edges");
    BRepFilletAPI_MakeChamfer mk(solid);
    for (const TopoDS_Edge& e : edges) {
        if (e.IsNull()) continue;
        // The faces on either side of the edge.
        TopoDS_Face first, second;
        for (TopExp_Explorer fx(solid, TopAbs_FACE); fx.More() && second.IsNull(); fx.Next()) {
            for (TopExp_Explorer ex(fx.Current(), TopAbs_EDGE); ex.More(); ex.Next()) {
                if (ex.Current().IsSame(e)) {
                    if (first.IsNull()) first = TopoDS::Face(fx.Current());
                    else if (!fx.Current().IsSame(first)) second = TopoDS::Face(fx.Current());
                    break;
                }
            }
        }
        if (first.IsNull()) throw std::runtime_error("an edge is on no face");
        const TopoDS_Face& f = (flip && !second.IsNull()) ? second : first;
        if (angle) mk.AddDA(d1, d2, e, f);
        else mk.Add(d1, d2, e, f);
    }
    mk.Build();
    if (!mk.IsDone()) throw std::runtime_error("BRepFilletAPI_MakeChamfer did not complete");
    TopoDS_Shape result = mk.Shape();
    if (result.IsNull()) throw std::runtime_error("BRepFilletAPI_MakeChamfer produced no shape");
    auto out = to_solid(result);
    std::unordered_map<uint64_t, uint64_t> relay;
    relay_from_builder(mk, solid, result, relay, BRepTools_History::TRelationType_Modified);
    relay_into_history(&relay, nullptr, out_history);
    return out;
}

std::unique_ptr<std::vector<TopoDS_Wire>> wires_from_edges(const std::vector<TopoDS_Edge>& edges, double tolerance)
{
    auto near = [tolerance](const gp_Pnt& p, const gp_Pnt& q) { return p.Distance(q) <= tolerance; };
    auto wires = std::make_unique<std::vector<TopoDS_Wire>>();
    std::vector<TopoDS_Edge> chain;
    gp_Pnt start, end;
    auto flush = [&]() {
        BRepBuilderAPI_MakeWire maker;
        for (const TopoDS_Edge& e : chain) maker.Add(e);
        if (!maker.IsDone()) throw std::runtime_error("edges do not connect into a wire");
        wires->push_back(maker.Wire());
        chain.clear();
    };
    for (const TopoDS_Edge& edge : edges) {
        // Edge::start_point reads the curve whatever the orientation, so orient from the curve.
        BRepAdaptor_Curve curve(edge);
        const gp_Pnt a = curve.Value(curve.FirstParameter()), b = curve.Value(curve.LastParameter());
        TopoDS_Edge e = TopoDS::Edge(edge.Oriented(TopAbs_FORWARD));
        if (chain.empty()) {
            start = a;
            end = b;
        } else {
            // The first edge's direction is settled by the second.
            if (chain.size() == 1 && !near(end, a) && !near(end, b) && (near(start, a) || near(start, b))) {
                chain.front().Reverse();
                std::swap(start, end);
            }
            if (near(end, a)) {
                end = b;
            } else if (near(end, b)) {
                e.Reverse();
                end = a;
            } else {
                throw std::runtime_error("an edge meets neither end of the previous one");
            }
        }
        chain.push_back(e);
        if (near(end, start)) flush();
    }
    if (!chain.empty()) flush();
    return wires;
}

// Build the profile face shared by make_extrude and make_revolve from closed
// loops; the first is the outer boundary.
static TopoDS_Face face_from_loops(const std::vector<TopoDS_Wire>& wires)
{
    if (wires.empty()) throw std::runtime_error("empty profile");
    if (!wires.empty() && !BRep_Tool::IsClosed(wires.back())) throw std::runtime_error("trailing edges do not close a loop");

    auto face_area = [](const TopoDS_Face& f) {
        GProp_GProps props;
        BRepGProp::SurfaceProperties(f, props);
        return props.Mass();
    };
    BRepBuilderAPI_MakeFace outer_only(wires.front());
    if (!outer_only.IsDone()) throw std::runtime_error("outer loop is not planar");
    const double outer_area = face_area(outer_only.Face());

    BRepBuilderAPI_MakeFace face_maker(wires.front());
    if (!face_maker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeFace did not complete");
    // A hole must wind against the outer loop or its area adds instead of
    // subtracting, and MakeFace::Add takes the wire as given. Rather than demand a
    // winding from the caller, add whichever orientation removes material.
    for (size_t i = 1; i < wires.size(); ++i) {
        BRepBuilderAPI_MakeFace trial(wires.front());
        trial.Add(wires[i]);
        if (!trial.IsDone()) throw std::runtime_error("hole loop is not planar");
        face_maker.Add(face_area(trial.Face()) < outer_area ? wires[i] : TopoDS::Wire(wires[i].Reversed()));
    }
    if (!face_maker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeFace did not complete");
    TopoDS_Face face = face_maker.Face();

    if (wires.size() > 1) {
        // Nothing above checks that a hole lies inside the outer loop; ShapeFix_Face
        // returns a Shell rather than a Face when the loops bound disjoint areas.
        ShapeFix_Face fixer(face);
        fixer.FixAddNaturalBoundMode() = 0;
        fixer.Perform();
        TopoDS_Shape fixed = fixer.Result();
        if (fixed.IsNull() || fixed.ShapeType() != TopAbs_FACE) throw std::runtime_error("a hole lies outside the outer loop");
        face = TopoDS::Face(fixed);
    }
    return face;
}

std::unique_ptr<TopoDS_Solid> make_extrude(
    const std::vector<TopoDS_Wire>& wires,
    double dx, double dy, double dz)
{
    // MakePrism accepts a zero vector and returns a degenerate solid.
    const gp_Vec dir(dx, dy, dz);
    if (dir.Magnitude() < Precision::Confusion()) throw std::runtime_error("direction is zero-length");
    TopoDS_Face face = face_from_loops(wires);
    BRepPrimAPI_MakePrism prism(face, dir);
    prism.Build();
    if (!prism.IsDone()) throw std::runtime_error("BRepPrimAPI_MakePrism did not complete");
    return to_solid(prism.Shape());
}

std::unique_ptr<TopoDS_Solid> make_revolve(
    const std::vector<TopoDS_Wire>& wires,
    double ox, double oy, double oz,
    double dx, double dy, double dz,
    double angle)
{
    const gp_Vec axis_vec(dx, dy, dz);
    if (axis_vec.Magnitude() < Precision::Confusion()) throw std::runtime_error("axis is zero-length");
    // MakeRevol takes an angle in [0, 2pi]; a negative angle turns the other way.
    if (std::abs(angle) < Precision::Angular() || std::abs(angle) > 2.0 * M_PI + Precision::Angular()) throw std::runtime_error("angle must be within (0, 2pi]");
    TopoDS_Face face = face_from_loops(wires);
    gp_Ax1 axis(gp_Pnt(ox, oy, oz), gp_Dir(axis_vec));
    if (angle < 0.0) axis.Reverse();
    BRepPrimAPI_MakeRevol revol(face, axis, std::abs(angle));
    revol.Build();
    if (!revol.IsDone()) throw std::runtime_error("BRepPrimAPI_MakeRevol did not complete");
    return to_solid(revol.Shape());
}

// Unified MakePipeShell wrapper.  Handles both single-profile sweep and
// multi-profile morphing sweep: each wire of `profile` is a section.
// `spine_wires` and, when orient == 3 (Auxiliary), `aux_spine` hold one wire.
std::unique_ptr<TopoDS_Solid> make_pipe_shell(
    const std::vector<TopoDS_Wire>& profile,
    const std::vector<TopoDS_Wire>& spine_wires,
    uint32_t orient,
    double ux, double uy, double uz,
    const std::vector<TopoDS_Wire>& aux_spine)
{
    if (profile.empty()) throw std::runtime_error("empty profile");
    if (spine_wires.size() != 1) throw std::runtime_error("spine edges do not connect into one wire");
    const TopoDS_Wire& spine = spine_wires.front();

    BRepOffsetAPI_MakePipeShell shell(spine);

    // Configure trihedron law.
    switch (orient) {
        case 0: {
            // Fixed: lock the trihedron to the spine-start frame.
            BRepAdaptor_CompCurve curve(spine);
            gp_Pnt start_pnt;
            gp_Vec start_tan;
            curve.D1(curve.FirstParameter(), start_pnt, start_tan);
            if (start_tan.Magnitude() < Precision::Confusion()) throw std::runtime_error("spine has no tangent at its start");
            gp_Dir tdir(start_tan);
            gp_Dir xref = (std::abs(tdir.X()) < 0.9) ? gp_Dir(1, 0, 0) : gp_Dir(0, 1, 0);
            gp_Ax2 fixed_ax2(start_pnt, tdir, xref);
            shell.SetMode(fixed_ax2);
            break;
        }
        case 1: {
            // Torsion: raw Frenet.
            shell.SetMode(true);
            break;
        }
        case 2: {
            // Up(v): fix the binormal direction.
            gp_Vec up_vec(ux, uy, uz);
            // Mendy CAD: no up vector means corrected Frenet, which turns
            // the profile with the path without twisting it, also along
            // straight stretches (pipes along 3D sketches).
            if (up_vec.Magnitude() < Precision::Confusion()) {
                shell.SetMode(false);
                break;
            }
            shell.SetMode(gp_Dir(up_vec));
            break;
        }
        case 3: {
            // Auxiliary: build aux spine wire and use it for twist control.
            if (aux_spine.size() != 1) throw std::runtime_error("auxiliary spine edges do not connect into one wire");
            shell.SetMode(aux_spine.front(), true);
            break;
        }
        default: {
            shell.SetMode(true);
            break;
        }
    }

    for (const TopoDS_Wire& w : profile) shell.Add(w, false, false);

    shell.Build();
    if (!shell.IsDone()) throw std::runtime_error("BRepOffsetAPI_MakePipeShell did not complete");
    if (!shell.MakeSolid()) throw std::runtime_error("profile is not closed, so the sweep is a shell rather than a solid");
    return to_solid(shell.Shape());
}

// Loft (skin) a solid through a sequence of cross-section wires.
//
// `wires` are the sections; ≥2 required. Built via
// BRepOffsetAPI_ThruSections with isSolid=true (cap open ends with planar
// faces). `ruled=false` gives B-spline / C² smoothed interpolation through
// all sections; `ruled=true` gives per-panel ruled (straight-line) surfaces
// between adjacent sections. Both pass through every section wire exactly.
std::unique_ptr<TopoDS_Solid> make_loft(
    const std::vector<TopoDS_Wire>& wires,
    bool ruled)
{
    BRepOffsetAPI_ThruSections loft(
        /*isSolid=*/true,
        /*isRuled=*/ruled,
        Precision::Confusion());

    if (wires.size() < 2) throw std::runtime_error("need at least 2 sections");
    for (const TopoDS_Wire& w : wires) loft.AddWire(w);

    loft.Build();
    if (!loft.IsDone()) throw std::runtime_error("BRepOffsetAPI_ThruSections did not complete");
    return to_solid(loft.Shape());
}

// Mendy CAD: a loft that may begin or end at a point. `tips` holds the
// start point and the end point (x, y, z each); `start` and `end` say
// which of them are used.
std::unique_ptr<TopoDS_Solid> make_loft_tips(
    const std::vector<TopoDS_Wire>& wires,
    bool ruled,
    rust::Slice<const double> tips,
    bool start,
    bool end)
{
    if (tips.size() < 6) throw std::runtime_error("loft tips need six numbers");
    if (wires.size() + (start ? 1 : 0) + (end ? 1 : 0) < 2) throw std::runtime_error("need at least 2 sections");
    if (wires.empty()) throw std::runtime_error("a loft needs at least one profile that is not a point");
    BRepOffsetAPI_ThruSections loft(/*isSolid=*/true, /*isRuled=*/ruled, Precision::Confusion());
    if (start) loft.AddVertex(BRepBuilderAPI_MakeVertex(gp_Pnt(tips[0], tips[1], tips[2])));
    for (const TopoDS_Wire& w : wires) loft.AddWire(w);
    if (end) loft.AddVertex(BRepBuilderAPI_MakeVertex(gp_Pnt(tips[3], tips[4], tips[5])));
    loft.Build();
    if (!loft.IsDone()) throw std::runtime_error("BRepOffsetAPI_ThruSections did not complete");
    return to_solid(loft.Shape());
}

// Mendy CAD: the wall between two lofts, the inner wholly inside the
// outer, with no boolean: with `cap_ends` the outer solid with the inner as
// a void, otherwise the two side surfaces sewn to a flat ring at each end
// (the first and last wires of both must then lie in the same planes).
std::unique_ptr<TopoDS_Solid> make_thin_loft(
    const std::vector<TopoDS_Wire>& outer,
    const std::vector<TopoDS_Wire>& inner,
    bool ruled,
    bool cap_ends)
{
    if (outer.size() < 2 || outer.size() != inner.size()) throw std::runtime_error("thin loft: the two sides need as many sections");
    auto skin = [&](const std::vector<TopoDS_Wire>& wires, bool solid) {
        BRepOffsetAPI_ThruSections loft(solid, ruled, Precision::Confusion());
        for (const TopoDS_Wire& w : wires) loft.AddWire(w);
        loft.Build();
        if (!loft.IsDone()) throw std::runtime_error("BRepOffsetAPI_ThruSections did not complete");
        return loft.Shape();
    };
    if (cap_ends) {
        TopoDS_Solid a = *to_solid(skin(outer, true));
        TopoDS_Solid b = *to_solid(skin(inner, true));
        BRepLib::OrientClosedSolid(a);
        BRepLib::OrientClosedSolid(b);
        TopExp_Explorer xa(a, TopAbs_SHELL), xb(b, TopAbs_SHELL);
        if (!xa.More() || !xb.More()) throw std::runtime_error("thin loft: no shell");
        BRepBuilderAPI_MakeSolid maker(TopoDS::Shell(xa.Current()));
        maker.Add(TopoDS::Shell(xb.Current().Reversed()));
        if (!maker.IsDone()) throw std::runtime_error("thin loft: the wall could not be made");
        return std::make_unique<TopoDS_Solid>(maker.Solid());
    }
    BRepBuilderAPI_Sewing sewing(1e-3);
    sewing.Add(skin(outer, false));
    sewing.Add(skin(inner, false));
    for (size_t i : {size_t(0), outer.size() - 1}) {
        BRepBuilderAPI_MakeFace ring(outer[i], true);
        if (!ring.IsDone()) throw std::runtime_error("thin loft: an end is not flat");
        ring.Add(TopoDS::Wire(inner[i].Reversed()));
        if (!ring.IsDone()) throw std::runtime_error("thin loft: an end ring could not be made");
        sewing.Add(ring.Face());
    }
    sewing.Perform();
    return solid_from_shell(sewing.SewedShape());
}

// Sew (stitch) free faces into a single closed shell and upgrade it to a
// solid. BRepBuilderAPI_Sewing merges boundary edges that coincide within
// `tolerance`; the sewn result must contain exactly one closed shell —
// gaps (open shell), leftover free faces, or multiple disconnected shells
// all return nullptr. The solid is oriented with BRepLib::OrientClosedSolid
// so the enclosed volume is positive regardless of input face orientation.
std::unique_ptr<TopoDS_Solid> make_sewn_solid(
    const std::vector<TopoDS_Face>& faces,
    double tolerance)
{
    if (faces.empty()) throw std::runtime_error("no faces");
    BRepBuilderAPI_Sewing sewing(tolerance);
    for (const auto& f : faces) sewing.Add(f);
    sewing.Perform();
    const TopoDS_Shape& sewn = sewing.SewedShape();
    if (sewn.IsNull()) throw std::runtime_error("BRepBuilderAPI_Sewing produced no shape");
    // Partial sewing leaves stray faces beside the shell; requiring one closed shell rejects them.
    return solid_from_shell(sewn);
}

// Offset the given faces of `shape` by signed `offset` along their normals; a
// SHELL/compound result is upgraded so Rust always receives a TopAbs_SOLID.
std::unique_ptr<TopoDS_Solid> make_offset(
    const TopoDS_Solid& shape,
    const std::vector<TopoDS_Face>& faces,
    double offset,
    double tolerance,
    rust::Vec<uint64_t>& out_history)
{
    // Per-face offsets need the Intersection join; Arc rejects them.
    BRepOffset_MakeOffset offsetter;
    offsetter.Initialize(
        shape, /*offset=*/ 0.0, tolerance,
        /*mode=*/ BRepOffset_Skin,
        /*intersection=*/ true,
        /*selfInter=*/ false,
        /*join=*/ GeomAbs_Intersection);
    for (const TopoDS_Face& f : faces) offsetter.SetOffsetOnFace(f, offset);
    offsetter.MakeOffsetShape();
    if (!offsetter.IsDone()) throw std::runtime_error("BRepOffset_MakeOffset did not complete");
    TopoDS_Shape result = offsetter.Shape();
    if (result.IsNull()) throw std::runtime_error("BRepOffset_MakeOffset produced no shape");
    std::unordered_map<uint64_t, uint64_t> relay;
    relay_from_builder(offsetter, shape, result, relay, BRepTools_History::TRelationType_Generated); // offset faces are Generated, not Modified; MakeSolid below reuses them
    relay_into_history(&relay, nullptr, out_history);
    return solid_from_shell(result);
}

// Interpolate each column of `points` along its first index at uniform
// parameters and return the poles transposed, so applying this twice yields the
// tensor-product pole grid of a surface interpolating the grid in both
// directions. GeomAPI_Interpolate's periodic solve gives C^(degree-1) seams;
// the non-periodic interpolator picks independent end derivatives, so wrapping
// an open interpolation with SetUPeriodic would leave a C^0 seam.
static NCollection_Array2<gp_Pnt> interpolate_columns(
    const NCollection_Array2<gp_Pnt>& points, bool periodic, Handle(Geom_BSplineCurve)& sample)
{
    const int n = points.NbRows(), m = points.NbColumns();
    Handle(NCollection_HArray1<double>) params = new NCollection_HArray1<double>(1, n + periodic);
    for (int k = 1; k <= params->Length(); ++k) params->SetValue(k, double(k - 1) / n);
    NCollection_Array2<gp_Pnt> poles;
    for (int j = 1; j <= m; ++j) {
        Handle(NCollection_HArray1<gp_Pnt>) column = new NCollection_HArray1<gp_Pnt>(1, n);
        for (int i = 1; i <= n; ++i) column->SetValue(i, points(i, j));
        GeomAPI_Interpolate interp(column, params, periodic, Precision::Confusion());
        interp.Perform();
        if (!interp.IsDone()) throw std::runtime_error("GeomAPI_Interpolate did not complete");
        sample = interp.Curve();
        if (j == 1) poles.Resize(1, m, 1, sample->NbPoles(), false);
        for (int i = 1; i <= sample->NbPoles(); ++i) poles.SetValue(j, i, sample->Pole(i));
    }
    return poles;
}

std::unique_ptr<TopoDS_Solid> make_bspline_solid(
    rust::Slice<const double> coords,
    uint32_t nu, uint32_t nv,
    bool u_periodic, bool v_periodic)
{
    if (u_periodic && !v_periodic) throw std::runtime_error("a U-periodic grid needs a periodic V; only open U ends are capped");

    NCollection_Array2<gp_Pnt> grid(1, nu, 1, nv);
    for (int i = 1; i <= int(nu); ++i) {
        for (int j = 1; j <= int(nv); ++j) {
            const double* p = &coords[(size_t(i - 1) * nv + (j - 1)) * 3];
            grid.SetValue(i, j, gp_Pnt(p[0], p[1], p[2]));
        }
    }
    Handle(Geom_BSplineCurve) u_sample, v_sample;
    NCollection_Array2<gp_Pnt> poles = interpolate_columns(interpolate_columns(grid, u_periodic, u_sample), v_periodic, v_sample);
    Handle(Geom_BSplineSurface) surface = new Geom_BSplineSurface(
        poles, u_sample->Knots(), v_sample->Knots(), u_sample->Multiplicities(), v_sample->Multiplicities(),
        u_sample->Degree(), v_sample->Degree(), u_periodic, v_periodic);

    BRepBuilderAPI_MakeFace face_maker(surface, Precision::Confusion());
    if (!face_maker.IsDone()) throw std::runtime_error("BRepBuilderAPI_MakeFace did not complete");
    TopoDS_Face side = face_maker.Face();

    // Open in both directions: the solid is the side the normal du x dv points to.
    if (!u_periodic && !v_periodic) {
        double u1, u2, v1, v2;
        surface->Bounds(u1, u2, v1, v2);
        gp_Pnt p;
        gp_Vec du, dv;
        surface->D1((u1 + u2) / 2, (v1 + v2) / 2, p, du, dv);
        gp_Vec n = du.Crossed(dv);
        if (n.Magnitude() < Precision::Confusion()) throw std::runtime_error("degenerate normal at the middle of the surface");
        Bnd_Box box;
        BRepBndLib::Add(side, box, false);
        BRepPrimAPI_MakeHalfSpace maker(side, p.Translated(n.Normalized() * (1e-3 * std::sqrt(box.SquareExtent()))));
        return std::make_unique<TopoDS_Solid>(maker.Solid());
    }

    // Cap each open U end with a plane on the side face's own boundary edge; the
    // seam edges are skipped, so a torus is the side face alone.
    BRep_Builder builder;
    TopoDS_Shell shell;
    builder.MakeShell(shell);
    builder.Add(shell, side);
    for (TopExp_Explorer ex(side, TopAbs_EDGE); ex.More(); ex.Next()) {
        const TopoDS_Edge& edge = TopoDS::Edge(ex.Current());
        if (BRep_Tool::IsClosed(edge, side)) continue;
        BRepBuilderAPI_MakeFace cap_maker(BRepBuilderAPI_MakeWire(edge).Wire(), /*OnlyPlane=*/true);
        if (!cap_maker.IsDone()) throw std::runtime_error("could not cap the U boundaries");
        TopoDS_Face cap = cap_maker.Face();
        // The shared edge must run opposite ways in the two faces.
        if (TopExp_Explorer(cap, TopAbs_EDGE).Current().Orientation() == edge.Orientation()) cap.Reverse();
        builder.Add(shell, cap);
    }
    return solid_from_shell(shell);
}

// ==================== Streambuf bridges (ffi.cpp-internal) ====================

// std::streambuf subclass that reads from a Rust `dyn Read` via FFI callback
class RustReadStreambuf : public std::streambuf {
public:
    explicit RustReadStreambuf(RustReader& reader) : reader_(reader) {}

protected:
    int_type underflow() override {
        rust::Slice<uint8_t> slice(
            reinterpret_cast<uint8_t*>(buf_), sizeof(buf_));
        size_t n = rust_reader_read(reader_, slice);
        if (n == 0) return traits_type::eof();
        setg(buf_, buf_, buf_ + n);
        return traits_type::to_int_type(*gptr());
    }

    // Override to keep the vtable slot resolved within this TU instead of
    // referencing `std::basic_streambuf<char>::seekpos`, whose mangling depends
    // on `std::fpos<mbstate_t>` — and `mbstate_t` is a typedef to the internal
    // `_Mbstatet` on gcc 15 mingw but a different name on gcc 14, so the
    // external symbol fails to resolve when the prebuilt ships gcc 14
    // libstdc++.a but downstream links with gcc 15.
    pos_type seekpos(pos_type, std::ios_base::openmode = std::ios_base::in | std::ios_base::out) override {
        return pos_type(off_type(-1));
    }

private:
    RustReader& reader_;
    char buf_[8192];
};

// std::streambuf subclass that writes to a Rust `dyn Write` via FFI callback
class RustWriteStreambuf : public std::streambuf {
public:
    explicit RustWriteStreambuf(RustWriter& writer) : writer_(writer) {}

    ~RustWriteStreambuf() override {
        sync();
    }

protected:
    int_type overflow(int_type ch) override {
        if (ch != traits_type::eof()) {
            buf_[pos_++] = static_cast<char>(ch);
            if (pos_ >= sizeof(buf_)) {
                if (!flush_buf()) return traits_type::eof();
            }
        }
        return ch;
    }

    std::streamsize xsputn(const char* s, std::streamsize count) override {
        std::streamsize written = 0;
        while (written < count) {
            std::streamsize space = sizeof(buf_) - pos_;
            std::streamsize chunk = std::min(count - written, space);
            std::memcpy(buf_ + pos_, s + written, chunk);
            pos_ += static_cast<size_t>(chunk);
            written += chunk;
            if (pos_ >= sizeof(buf_)) {
                if (!flush_buf()) return written;
            }
        }
        return written;
    }

    int sync() override {
        return flush_buf() ? 0 : -1;
    }

    // See RustReadStreambuf::seekpos — same gcc 14/15 `_Mbstatet` mangling fix.
    pos_type seekpos(pos_type, std::ios_base::openmode = std::ios_base::in | std::ios_base::out) override {
        return pos_type(off_type(-1));
    }

private:
    bool flush_buf() {
        if (pos_ == 0) return true;
        rust::Slice<const uint8_t> slice(
            reinterpret_cast<const uint8_t*>(buf_), pos_);
        size_t n = rust_writer_write(writer_, slice);
        if (n < pos_) return false;
        pos_ = 0;
        return true;
    }

    RustWriter& writer_;
    char buf_[8192];
    size_t pos_ = 0;
};



std::unique_ptr<std::vector<TopoDS_Solid>> read_brep_stream(
    rust::Slice<const uint8_t> data, size_t& out_consumed)
{
    // istringstream because BinTools::Read seeks backwards to shared sub-shapes.
    std::istringstream iss(
        std::string(reinterpret_cast<const char*>(data.data()), data.size()));

    TopoDS_Shape shape;
    try {
        BinTools::Read(shape, iss);
    } catch (const Standard_Failure& f) {
        // OCCT raises this one without a message; out_consumed stays untouched.
        throw std::runtime_error(std::string("BinTools::Read failed: ") + f.what());
    }
    if (shape.IsNull()) throw std::runtime_error("BinTools::Read produced no shape");

    // clear() is load-bearing: a payload read to its last byte leaves eofbit set, and
    // tellg()'s sentry then turns that into failbit and returns -1.
    iss.clear();
    out_consumed = static_cast<size_t>(iss.tellg());
    return solids_of(shape);
}

void write_brep_stream(const std::vector<TopoDS_Solid>& solids, RustWriter& writer) {
    RustWriteStreambuf sbuf(writer);
    std::ostream os(&sbuf);
    // Without triangles: a stored triangulation tightens BRepBndLib boxes after a read.
    BinTools::Write(compound_of(solids), os, false, false, BinTools_FormatVersion_CURRENT);
    if (!os.good()) throw std::runtime_error("stream write failed");
}

} // namespace cadrum

#include <StepVisual_OverRidingStyledItem.hxx>
#include <StepShape_ShapeRepresentation.hxx>
#include <Transfer_TransientProcess.hxx>
#include <Interface_Graph.hxx>
#include <Interface_EntityIterator.hxx>
#include <Quantity_Color.hxx>
#include <NCollection_Sequence.hxx>
#include <STEPControl_Controller.hxx>
#include <STEPControl_ActorWrite.hxx>
#include <STEPConstruct.hxx>
#include <STEPConstruct_Styles.hxx>
#include <STEPConstruct_RenderingProperties.hxx>
#include <StepVisual_MechanicalDesignGeometricPresentationRepresentation.hxx>
#include <StepVisual_StyledItem.hxx>
#include <StepVisual_Colour.hxx>
#include <StepVisual_ColourRgb.hxx>
#include <StepRepr_RepresentationContext.hxx>
#include <StepData_StepModel.hxx>
#include <Transfer_FinderProcess.hxx>
#include <Transfer_TransientListBinder.hxx>
#include <TransferBRep.hxx>
#include <TransferBRep_ShapeMapper.hxx>
#include <XSControl_WorkSession.hxx>
#include <XSControl_TransferWriter.hxx>
#include <StepShape_ShapeDefinitionRepresentation.hxx>
#include <StepRepr_PropertyDefinition.hxx>
#include <StepBasic_ProductDefinition.hxx>
#include <StepBasic_ProductDefinitionFormation.hxx>
#include <StepBasic_Product.hxx>
#include <TCollection_HAsciiString.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <NCollection_Map.hxx>
#include <NCollection_DataMap.hxx>
#include <TCollection_AsciiString.hxx>
#include <optional>

namespace cadrum {

// IsOverriden in STEPCAFControl_Reader.cxx: a root style yields only to another root style.
static bool is_overridden(const Interface_Graph& graph, const Handle(StepVisual_StyledItem)& style, bool root)
{
    for (Interface_EntityIterator it = graph.Sharings(style); it.More(); it.Next()) {
        Handle(StepVisual_OverRidingStyledItem) over = Handle(StepVisual_OverRidingStyledItem)::DownCast(it.Value());
        if (over.IsNull()) continue;
        if (!root) return true;
        Handle(Standard_Transient) item = over->ItemAP242().Value();
        if (!item.IsNull() && item->IsKind(STANDARD_TYPE(StepShape_ShapeRepresentation))) return true;
    }
    return false;
}

// SetStyle in STEPCAFControl_Reader.cxx reduced to surface colors, the only ones cadrum keeps.
// Instances share their TShape with the part, so component styles need no instance lookup.
static void paint(const STEPConstruct_Styles& styles, const Handle(StepVisual_StyledItem)& style,
                  std::vector<std::pair<TopoDS_Shape, Quantity_Color>>& painted)
{
    if (style.IsNull()) return;
    Handle(StepVisual_OverRidingStyledItem) over = Handle(StepVisual_OverRidingStyledItem)::DownCast(style);
    if (!over.IsNull()) paint(styles, over->OverRiddenStyle(), painted);

    Handle(StepVisual_Colour) surf, bound, curve;
    STEPConstruct_RenderingProperties props;
    bool component = false;
    styles.GetColors(style, surf, bound, curve, props, component);
    // Quantity_Color holds sRGB as stored, bypassing DecodeColor's sRGB-to-linear step.
    Quantity_Color color;
    Handle(StepVisual_ColourRgb) rgb = Handle(StepVisual_ColourRgb)::DownCast(surf);
    if (!rgb.IsNull()) {
        color.SetValues(rgb->Red(), rgb->Green(), rgb->Blue(), Quantity_TOC_RGB);
    } else {
        if (!surf.IsNull()) STEPConstruct_Styles::DecodeColor(surf, color);
        else if (props.IsDefined()) color = props.GetRGBAColor().GetRGB();
        else return;
        double r, g, b;
        color.Values(r, g, b, Quantity_TOC_sRGB);
        color.SetValues(r, g, b, Quantity_TOC_RGB);
    }

    const Handle(Transfer_TransientProcess)& tp = styles.TransientProcess();
    int index = tp->MapIndex(style->ItemAP242().Value());
    if (index <= 0) return;
    TopoDS_Shape shape = TransferBRep::ShapeResult(tp->MapItem(index));
    if (!shape.IsNull()) painted.emplace_back(shape, color);
}

// Face and solid keys share one map: a TShape* is unique across shape types. A color on a
// compound reaches its solids unless a solid has its own; it is not expanded onto faces.
static void collect_colors(
    const std::vector<std::pair<TopoDS_Shape, Quantity_Color>>& painted,
    std::unordered_map<uint64_t, std::array<float, 3>>& colorMap)
{
    std::unordered_map<uint64_t, std::array<float, 3>> inherited;
    for (const auto& [shape, color] : painted) {
        std::array<float, 3> rgb = {(float)color.Red(), (float)color.Green(), (float)color.Blue()};
        TopAbs_ShapeEnum type = shape.ShapeType();
        if (type == TopAbs_FACE || type == TopAbs_SOLID) {
            colorMap[reinterpret_cast<uint64_t>(shape.TShape().get())] = rgb;
            continue;
        }
        for (TopExp_Explorer ex(shape, TopAbs_SOLID); ex.More(); ex.Next()) {
            inherited[reinterpret_cast<uint64_t>(ex.Current().TShape().get())] = rgb;
        }
        // Mendy CAD: a surface body, or the shell of a solid: its faces.
        if (type == TopAbs_SHELL || !TopExp_Explorer(shape, TopAbs_SOLID).More()) {
            for (TopExp_Explorer ex(shape, TopAbs_FACE); ex.More(); ex.Next()) {
                inherited[reinterpret_cast<uint64_t>(ex.Current().TShape().get())] = rgb;
            }
        }
    }
    colorMap.insert(inherited.begin(), inherited.end());
}

std::unique_ptr<std::vector<TopoDS_Solid>> read_step_color_stream(
    RustReader&          reader,
    rust::Vec<uint64_t>& out_ids,
    rust::Vec<float>&    out_rgb)
{
    STEPControl_Reader step_reader;
    RustReadStreambuf sbuf(reader);
    std::istream is(&sbuf);
    if (step_reader.ReadStream("stream", is) != IFSelect_RetDone) throw std::runtime_error("STEPControl_Reader could not read the stream");
    step_reader.TransferRoots(Message_ProgressRange());

    BRep_Builder builder;
    TopoDS_Compound compound;
    builder.MakeCompound(compound);
    for (int i = 1; i <= step_reader.NbShapes(); i++) {
        builder.Add(compound, step_reader.Shape(i));
    }

    // Root styles first, as leaf styles override them; a later style wins on the same shape.
    std::vector<std::pair<TopoDS_Shape, Quantity_Color>> painted;
    STEPConstruct_Styles styles(step_reader.WS());
    if (styles.LoadStyles()) {
        const Interface_Graph& graph = styles.Graph();
        for (int i = 1; i <= styles.NbRootStyles(); i++) {
            if (!is_overridden(graph, styles.RootStyle(i), true)) paint(styles, styles.RootStyle(i), painted);
        }
        for (int i = 1; i <= styles.NbStyles(); i++) {
            if (!is_overridden(graph, styles.Style(i), false)) paint(styles, styles.Style(i), painted);
        }
    }

    std::unordered_map<uint64_t, std::array<float, 3>> colorMap;
    collect_colors(painted, colorMap);

    // Recover Solids from disjoint shells / loose faces (#129); also remaps
    // colorMap keys for faces whose TShape* changed during sewing.
    TopoDS_Shape post = try_sew_orphan_faces(compound, &colorMap);

    // Walk the POST-processed shape so sewing's new TShape* are picked up, and
    // entries it no longer holds are dropped by not being reached.
    auto emit = [&](const TopoDS_Shape& sub) {
        uint64_t id = reinterpret_cast<uint64_t>(sub.TShape().get());
        auto it = colorMap.find(id);
        if (it == colorMap.end()) return;
        out_ids.push_back(id);
        out_rgb.push_back(it->second[0]);
        out_rgb.push_back(it->second[1]);
        out_rgb.push_back(it->second[2]);
    };
    for (TopExp_Explorer ex(post, TopAbs_FACE); ex.More(); ex.Next()) {
        emit(ex.Current());
    }
    for (TopExp_Explorer ex(post, TopAbs_SOLID); ex.More(); ex.Next()) {
        emit(ex.Current());
    }

    return solids_of(post);
}

// STEPCAFControl_ActorWrite with no registered assembly: a compound is never
// split into an assembly, so the solids share one shape representation.
class FlatActorWrite : public STEPControl_ActorWrite {
public:
    bool IsAssembly(const Handle(StepData_StepModel)&, TopoDS_Shape&) const override { return false; }
};

class FlatController : public STEPControl_Controller {
public:
    FlatController() { myAdaptorWrite = new FlatActorWrite; }
};

// Copy of FindEntities in STEPCAFControl_Writer.cxx: falls back to the pieces a
// shape was split into during shape processing.
static void find_entities(const Handle(Transfer_FinderProcess)& fp, const TopoDS_Shape& shape,
                          NCollection_Sequence<Handle(StepRepr_RepresentationItem)>& items)
{
    TopLoc_Location loc;
    Handle(StepRepr_RepresentationItem) item = STEPConstruct::FindEntity(fp, shape, loc);
    if (!item.IsNull()) {
        items.Append(item);
        return;
    }
    Handle(Transfer_Binder) binder = fp->Find(TransferBRep::ShapeMapper(fp, shape));
    if (binder.IsNull()) return;
    Handle(Transfer_TransientListBinder) list = Handle(Transfer_TransientListBinder)::DownCast(binder);
    if (list.IsNull()) {
        for (TopoDS_Iterator it(shape); it.More(); it.Next()) {
            Handle(StepRepr_RepresentationItem) sub = STEPConstruct::FindEntity(fp, it.Value(), loc);
            if (!sub.IsNull()) items.Append(sub);
        }
        return;
    }
    for (int i = 1; i <= list->NbTransients(); i++) {
        Handle(StepRepr_RepresentationItem) sub = Handle(StepRepr_RepresentationItem)::DownCast(list->Transient(i));
        if (!sub.IsNull()) items.Append(sub);
    }
}

struct StyleWriter {
    STEPConstruct_Styles& styles;
    const std::unordered_map<uint64_t, Quantity_Color>& colors;
    NCollection_Map<TopoDS_Shape, TopTools_ShapeMapHasher> seen;
    NCollection_DataMap<TCollection_AsciiString, Handle(Standard_Transient)> dpdcs;
    NCollection_DataMap<gp_Pnt, Handle(Standard_Transient)> rgbs;

    // MakeSTEPStyles in STEPCAFControl_Writer.cxx for a visible, non-component shape
    // with surface colors only: a style on a solid overrides into its faces.
    void walk(const TopoDS_Shape& shape, const Handle(StepVisual_StyledItem)& over, const Quantity_Color* inherit) {
        if (!seen.Add(shape)) return;
        std::optional<Quantity_Color> color;
        if (inherit) color = *inherit;
        TopAbs_ShapeEnum type = shape.ShapeType();
        if (type == TopAbs_SOLID || type == TopAbs_FACE) {
            auto it = colors.find(reinterpret_cast<uint64_t>(shape.TShape().get()));
            if (it != colors.end()) color = it->second;
        }
        Handle(StepVisual_StyledItem) style = over;
        bool own = color.has_value();
        if (own && type != TopAbs_COMPOUND) {
            // EncodeColor gamma-shifts COLOUR_RGB, so it only writes 0/1 colors: the eight
            // pre-defined ones, which gamma leaves unchanged.
            gp_Pnt key(color->Red(), color->Green(), color->Blue());
            auto unit = [](double c) { return c == 0.0 || c == 1.0; };
            Handle(Standard_Transient) surf;
            if (unit(key.X()) && unit(key.Y()) && unit(key.Z())) {
                surf = STEPConstruct_Styles::EncodeColor(*color, dpdcs, rgbs);
            } else if (!rgbs.Find(key, surf)) {
                Handle(StepVisual_ColourRgb) rgb = new StepVisual_ColourRgb;
                rgb->Init(new TCollection_HAsciiString(""), key.X(), key.Y(), key.Z());
                surf = *rgbs.Bound(key, rgb);
            }
            NCollection_Sequence<Handle(StepRepr_RepresentationItem)> items;
            find_entities(styles.FinderProcess(), shape, items);
            for (const Handle(StepRepr_RepresentationItem)& item : items) {
                Handle(StepVisual_PresentationStyleAssignment) psa =
                    styles.MakeColorPSA(item, Handle(StepVisual_Colour)::DownCast(surf), nullptr, STEPConstruct_RenderingProperties());
                style = styles.AddStyle(item, psa, over);
                own = false;
            }
        }
        if (type == TopAbs_EDGE) return;
        for (TopoDS_Iterator it(shape); it.More(); it.Next()) {
            walk(it.Value(), style, own ? &*color : nullptr);
        }
    }
};

void write_step_color_stream(
    const std::vector<TopoDS_Solid>& solids,
    rust::Slice<const uint64_t>      ids,
    rust::Slice<const float>         rgb,
    RustWriter&                      writer)
{
    // Open surfaces are only carried as solids.
    TopoDS_Compound shape;
    BRep_Builder builder;
    builder.MakeCompound(shape);
    for (const auto& s : solids) {
        TopExp_Explorer x(s, TopAbs_SHELL);
        if (x.More() && !BRep_Tool::IsClosed(x.Current())) builder.Add(shape, x.Current());
        else builder.Add(shape, s);
    }
    std::unordered_map<uint64_t, Quantity_Color> colors;
    for (size_t i = 0; i < ids.size(); i++) {
        colors[ids[i]] = Quantity_Color(rgb[3*i], rgb[3*i+1], rgb[3*i+2], Quantity_TOC_RGB);
    }

    STEPControl_Writer step_writer;
    Handle(XSControl_WorkSession) ws = step_writer.WS();
    ws->SetController(new FlatController);
    if (step_writer.Transfer(shape, STEPControl_AsIs, false) != IFSelect_RetDone) throw std::runtime_error("STEPControl_Writer could not transfer the shape");
    ws->ComputeGraph(true);

    // XCAF names a shape label after its type, and STEPCAFControl_Writer writes that name to the product.
    Handle(Transfer_FinderProcess) fp = ws->TransferWriter()->FinderProcess();
    Handle(StepShape_ShapeDefinitionRepresentation) sdr;
    if (fp->FindTypedTransient(TransferBRep::ShapeMapper(fp, shape), STANDARD_TYPE(StepShape_ShapeDefinitionRepresentation), sdr)) {
        Handle(StepBasic_Product) product = sdr->Definition().PropertyDefinition()->Definition().ProductDefinition()->Formation()->OfProduct();
        Handle(TCollection_HAsciiString) name = new TCollection_HAsciiString("COMPOUND");
        product->SetId(name);
        product->SetName(name);
    }

    STEPConstruct_Styles styles(ws);
    Handle(StepRepr_RepresentationContext) context = styles.FindContext(shape);
    if (!context.IsNull()) {
        StyleWriter{styles, colors, {}, {}, {}}.walk(shape, nullptr, nullptr);
        Handle(StepData_StepModel) model = step_writer.Model();
        Handle(StepVisual_MechanicalDesignGeometricPresentationRepresentation) mdgpr;
        if (styles.CreateMDGPR(context, mdgpr, model)) model->AddWithRefs(mdgpr);
    }
    ws->ComputeGraph(true);

    RustWriteStreambuf sbuf(writer);
    std::ostream os(&sbuf);
    if (step_writer.WriteStream(os) != IFSelect_RetDone) throw std::runtime_error("STEPControl_Writer could not write the stream");
}

} // namespace cadrum

