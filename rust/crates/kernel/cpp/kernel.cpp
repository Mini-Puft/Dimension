// Thin C layer over OpenCascade: only the calls Dimension makes, plain arrays in and out.
// Nothing here decides anything about drawings; filtering and naming is done in Rust.
#include <algorithm>
#include <cmath>
#include <exception>
#include <string>
#include <vector>

#include <BRepAdaptor_Curve.hxx>
#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepGProp.hxx>
#include <BRepMesh_IncrementalMesh.hxx>
#include <BRepPrimAPI_MakeBox.hxx>
#include <BRepPrimAPI_MakeHalfSpace.hxx>
#include <BRepTools.hxx>
#include <BRepTools_WireExplorer.hxx>
#include <BRep_Builder.hxx>
#include <BRep_Tool.hxx>
#include <Bnd_Box.hxx>
#include <GCPnts_QuasiUniformDeflection.hxx>
#include <GProp_GProps.hxx>
#include <HLRAlgo_Projector.hxx>
#include <HLRBRep_Algo.hxx>
#include <HLRBRep_HLRToShape.hxx>
#include <HLRBRep_PolyAlgo.hxx>
#include <HLRBRep_PolyHLRToShape.hxx>
#include <IFSelect_ReturnStatus.hxx>
#include <IGESControl_Reader.hxx>
#include <Message.hxx>
#include <Message_Messenger.hxx>
#include <Message_Printer.hxx>
#include <NCollection_IndexedMap.hxx>
#include <Poly_Triangulation.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <ShapeUpgrade_UnifySameDomain.hxx>
#include <Standard_Failure.hxx>
#include <TopExp.hxx>
#include <TopExp_Explorer.hxx>
#include <TopLoc_Location.hxx>
#include <TopTools_ShapeMapHasher.hxx>
#include <TopoDS.hxx>
#include <TopoDS_Compound.hxx>
#include <TopoDS_Shape.hxx>
#include <gp_Ax1.hxx>
#include <gp_Ax2.hxx>
#include <gp_Circ.hxx>
#include <gp_Cone.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Elips.hxx>
#include <gp_Pln.hxx>
#include <gp_Sphere.hxx>
#include <gp_Torus.hxx>
#include <gp_Trsf.hxx>

using ShapeMap = NCollection_IndexedMap<TopoDS_Shape, TopTools_ShapeMapHasher>;

struct Out
{
  std::vector<double>      f;
  std::vector<long long>   n;
  std::string              err;
};

namespace
{
void quiet()
{
  // OpenCascade reports transfers on stdout, which carries the AI connection. Take its printers away.
  static bool done = false;
  if (!done)
  {
    Message::DefaultMessenger()->ChangePrinters().Clear();
    done = true;
  }
}

template <class F>
bool guard(Out* out, F&& body)
{
  quiet();
  try
  {
    body();
    return true;
  }
  catch (const std::exception& e)
  {
    if (out)
      out->err = e.what() && *e.what() ? e.what() : "geometry kernel error";
  }
  catch (...)
  {
    if (out)
      out->err = "geometry kernel error";
  }
  return false;
}

void put(Out* o, const gp_XYZ& p) { o->f.insert(o->f.end(), {p.X(), p.Y(), p.Z()}); }
void put(Out* o, const gp_Pnt& p) { put(o, p.XYZ()); }
void put(Out* o, const gp_Dir& d) { put(o, d.XYZ()); }
gp_Pnt pnt(const double* p) { return gp_Pnt(p[0], p[1], p[2]); }
gp_Dir dir(const double* p) { return gp_Dir(p[0], p[1], p[2]); }

void bbox(const TopoDS_Shape& s, double* out)
{
  Bnd_Box box;
  box.SetGap(0.0);
  try
  {
    int count = 0;
    for (TopExp_Explorer e(s, TopAbs_FACE); e.More(); e.Next())
      ++count;
    if (count > 2500)
    {
      BRepMesh_IncrementalMesh(s, 0.1, false, 0.5, true);
      BRepBndLib::AddOptimal(s, box, true, false);
    }
    else
      BRepBndLib::AddOptimal(s, box, false, false);
  }
  catch (...)
  {
    BRepBndLib::Add(s, box);
  }
  if (box.IsVoid())
  {
    std::fill(out, out + 6, 0.0);
    return;
  }
  const gp_Pnt a = box.CornerMin(), b = box.CornerMax();
  out[0] = a.X(); out[1] = a.Y(); out[2] = a.Z();
  out[3] = b.X(); out[4] = b.Y(); out[5] = b.Z();
}

// Every edge as a polyline: count in n, x y in f. Returns how many were added.
long long polylines(const TopoDS_Shape& s, double deflection, Out* o)
{
  long long made = 0;
  if (s.IsNull())
    return 0;
  for (TopExp_Explorer e(s, TopAbs_EDGE); e.More(); e.Next())
  {
    try
    {
      BRepAdaptor_Curve             curve(TopoDS::Edge(e.Current()));
      GCPnts_QuasiUniformDeflection d(curve, deflection);
      if (!d.IsDone() || d.NbPoints() < 2)
        continue;
      const size_t start = o->f.size();
      double       length = 0.0;
      for (int i = 1; i <= d.NbPoints(); ++i)
      {
        const gp_Pnt p = d.Value(i);
        if (i > 1)
          length += std::hypot(p.X() - o->f[o->f.size() - 2], p.Y() - o->f[o->f.size() - 1]);
        o->f.push_back(p.X());
        o->f.push_back(p.Y());
      }
      if (!(length > 1e-4))
      {
        o->f.resize(start);
        continue;
      }
      o->n.push_back(d.NbPoints());
      ++made;
    }
    catch (...)
    {
    }
  }
  return made;
}

long long segments(const TopoDS_Shape& s, Out* o)
{
  long long made = 0;
  if (s.IsNull())
    return 0;
  for (TopExp_Explorer e(s, TopAbs_EDGE); e.More(); e.Next())
  {
    try
    {
      BRepAdaptor_Curve curve(TopoDS::Edge(e.Current()));
      const gp_Pnt      a = curve.Value(curve.FirstParameter()), b = curve.Value(curve.LastParameter());
      if (std::abs(a.X() - b.X()) + std::abs(a.Y() - b.Y()) > 1e-6)
      {
        o->f.insert(o->f.end(), {a.X(), a.Y(), b.X(), b.Y()});
        ++made;
      }
    }
    catch (...)
    {
    }
  }
  return made;
}

// 25 numbers per face, see FaceRaw in lib.rs.
void face_record(const TopoDS_Face& face, bool area, Out* o)
{
  double r[25] = {0};
  int    kind  = -1;
  try
  {
    BRepAdaptor_Surface s(face);
    double              u0, u1, v0, v1;
    BRepTools::UVBounds(face, u0, u1, v0, v1);
    gp_Pnt centre;
    if (area)
    {
      GProp_GProps props;
      BRepGProp::SurfaceProperties(face, props);
      r[1]   = std::abs(props.Mass());
      centre = props.CentreOfMass();
    }
    else
      centre = s.Value((u0 + u1) / 2, (v0 + v1) / 2);
    r[2] = centre.X(); r[3] = centre.Y(); r[4] = centre.Z();
    r[5] = u0; r[6] = u1; r[7] = v0; r[8] = v1;
    r[9]       = face.Orientation() == TopAbs_REVERSED ? 1.0 : 0.0;
    auto frame = [&](const gp_Pnt& at, const gp_Dir& axis, const gp_Dir& x) {
      r[10] = at.X(); r[11] = at.Y(); r[12] = at.Z();
      r[13] = axis.X(); r[14] = axis.Y(); r[15] = axis.Z();
      r[16] = x.X(); r[17] = x.Y(); r[18] = x.Z();
    };
    switch (s.GetType())
    {
      case GeomAbs_Plane: {
        const gp_Pln p = s.Plane();
        frame(p.Location(), p.Axis().Direction(), p.Position().XDirection());
        kind = 0;
        break;
      }
      case GeomAbs_Cylinder: {
        const gp_Cylinder c = s.Cylinder();
        frame(c.Location(), c.Axis().Direction(), c.Position().XDirection());
        r[19] = c.Radius();
        kind  = 1;
        break;
      }
      case GeomAbs_Cone: {
        const gp_Cone c = s.Cone();
        frame(c.Location(), c.Axis().Direction(), c.Position().XDirection());
        r[19] = c.RefRadius();
        r[20] = c.SemiAngle();
        kind  = 2;
        break;
      }
      case GeomAbs_Torus: {
        const gp_Torus t = s.Torus();
        frame(t.Location(), t.Axis().Direction(), t.Position().XDirection());
        r[19] = t.MinorRadius();
        r[20] = t.MajorRadius();
        kind  = 3;
        break;
      }
      case GeomAbs_Sphere: {
        const gp_Sphere b = s.Sphere();
        frame(b.Location(), b.Position().Direction(), b.Position().XDirection());
        r[19] = b.Radius();
        kind  = 4;
        break;
      }
      default:
        kind = 5;
    }
  }
  catch (...)
  {
    kind = -1;
  }
  r[0] = kind;
  o->f.insert(o->f.end(), r, r + 25);
}

// 94 numbers per edge, see EdgeRaw in lib.rs.
void edge_record(const TopoDS_Edge& edge, Out* o)
{
  std::vector<double> r(94, 0.0);
  r[0] = -1;
  try
  {
    BRepAdaptor_Curve c(edge);
    const double      u0 = c.FirstParameter(), u1 = c.LastParameter();
    if (std::isfinite(u0) && std::isfinite(u1))
    {
      auto at = [&](size_t i, const gp_XYZ& p) { r[i] = p.X(); r[i + 1] = p.Y(); r[i + 2] = p.Z(); };
      r[1] = u0;
      r[2] = u1;
      at(3, c.Value(u0).XYZ());
      at(6, c.Value(u1).XYZ());
      at(9, c.Value((u0 + u1) * 0.5).XYZ());
      int kind = 3;
      if (c.GetType() == GeomAbs_Line)
        kind = 0;
      else
      {
        for (int k = 0; k <= 24; ++k)
          at(12 + 3 * k, c.Value(u0 + (u1 - u0) * k / 24).XYZ());
        if (c.GetType() == GeomAbs_Circle)
        {
          const gp_Circ q = c.Circle();
          at(87, q.Location().XYZ());
          at(90, q.Axis().Direction().XYZ());
          r[93] = q.Radius();
          kind  = 1;
        }
        else if (c.GetType() == GeomAbs_Ellipse)
        {
          const gp_Elips q = c.Ellipse();
          at(87, q.Location().XYZ());
          at(90, q.Axis().Direction().XYZ());
          r[93] = q.MajorRadius();
          kind  = 2;
        }
      }
      r[0] = kind;
    }
  }
  catch (...)
  {
    r[0] = -1;
  }
  o->f.insert(o->f.end(), r.begin(), r.end());
}

TopoDS_Shape half_space(const gp_Pnt& at, const gp_Dir& d, double reach, bool towards)
{
  const TopoDS_Face face = BRepBuilderAPI_MakeFace(gp_Pln(at, d), -reach, reach, -reach, reach).Face();
  const gp_Vec      v(d);
  return BRepPrimAPI_MakeHalfSpace(face, at.Translated(v * (towards ? reach : -reach))).Solid();
}
} // namespace

extern "C"
{
  Out*             dk_out_new() { return new Out(); }
  void             dk_out_free(Out* o) { delete o; }
  const double*    dk_out_f(const Out* o, size_t* len) { *len = o->f.size(); return o->f.data(); }
  const long long* dk_out_n(const Out* o, size_t* len) { *len = o->n.size(); return o->n.data(); }
  const char*      dk_out_err(const Out* o, size_t* len) { *len = o->err.size(); return o->err.data(); }

  void          dk_free(TopoDS_Shape* s) { delete s; }
  TopoDS_Shape* dk_clone(const TopoDS_Shape* s) { return new TopoDS_Shape(*s); }

  // kind 0 STEP, 1 IGES, 2 the kernel's own BREP text. err "status" when the file cannot be read.
  TopoDS_Shape* dk_read(const char* path, int kind, Out* o)
  {
    TopoDS_Shape* made = nullptr;
    guard(o, [&] {
      TopoDS_Shape shape;
      if (kind == 2)
      {
        if (!BRepTools::Read(shape, path, BRep_Builder()))
        {
          o->err = "status";
          return;
        }
      }
      else
      {
        STEPControl_Reader step;
        IGESControl_Reader iges;
        XSControl_Reader&  reader = kind == 0 ? static_cast<XSControl_Reader&>(step) : static_cast<XSControl_Reader&>(iges);
        const auto status = kind == 0 ? step.ReadFile(path) : iges.ReadFile(path);
        if (status != IFSelect_RetDone)
        {
          o->err = "status";
          return;
        }
        reader.TransferRoots();
        shape = reader.OneShape();
      }
      if (shape.IsNull())
        o->err = "empty";
      else
        made = new TopoDS_Shape(shape);
    });
    return made;
  }

  bool dk_write_step(const TopoDS_Shape* s, const char* path, Out* o)
  {
    bool ok = false;
    guard(o, [&] {
      STEPControl_Writer w;
      w.Transfer(*s, STEPControl_AsIs);
      ok = w.Write(path) == IFSelect_RetDone;
    });
    return ok;
  }

  bool dk_write_brep(const TopoDS_Shape* s, const char* path, Out* o)
  {
    bool ok = false;
    guard(o, [&] { ok = BRepTools::Write(*s, path); });
    return ok;
  }

  bool dk_bbox(const TopoDS_Shape* s, double* out, Out* o) { return guard(o, [&] { bbox(*s, out); }); }

  double dk_volume(const TopoDS_Shape* s, Out* o)
  {
    double v = 0.0;
    guard(o, [&] {
      GProp_GProps props;
      BRepGProp::VolumeProperties(*s, props);
      v = props.Mass();
    });
    return v;
  }

  // n: faces, edges, solids; then per edge: 1 seam, 2 degenerate, 0 otherwise; then per face: count, edge numbers;
  // then per solid: count, face numbers. f: faces x 25, then edges x 94. Numbers are 1-based as in the ids.
  bool dk_body(const TopoDS_Shape* s, long long heavy_faces, Out* o)
  {
    return guard(o, [&] {
      ShapeMap faces, edges;
      TopExp::MapShapes(*s, TopAbs_FACE, faces);
      TopExp::MapShapes(*s, TopAbs_EDGE, edges);
      std::vector<TopoDS_Shape> solids;
      for (TopExp_Explorer e(*s, TopAbs_SOLID); e.More(); e.Next())
        solids.push_back(e.Current());
      o->n = {faces.Extent(), edges.Extent(), (long long)solids.size()};
      const size_t flags = o->n.size();
      o->n.resize(flags + edges.Extent(), 0);
      const bool heavy = faces.Extent() > heavy_faces;
      for (int i = 1; i <= faces.Extent(); ++i)
      {
        const TopoDS_Face face = TopoDS::Face(faces.FindKey(i));
        face_record(face, !heavy, o);
        const size_t at = o->n.size();
        o->n.push_back(0);
        for (TopExp_Explorer e(face, TopAbs_EDGE); e.More(); e.Next())
        {
          const int k = edges.FindIndex(e.Current());
          if (k <= 0)
            continue;
          if (!o->n[flags + k - 1] && BRep_Tool::IsClosed(TopoDS::Edge(e.Current()), face))
            o->n[flags + k - 1] = 1;
          o->n.push_back(k);
          ++o->n[at];
        }
      }
      for (const TopoDS_Shape& solid : solids)
      {
        const size_t at = o->n.size();
        o->n.push_back(0);
        for (TopExp_Explorer e(solid, TopAbs_FACE); e.More(); e.Next())
        {
          o->n.push_back(faces.FindIndex(e.Current()));
          ++o->n[at];
        }
      }
      for (int i = 1; i <= edges.Extent(); ++i)
      {
        const TopoDS_Edge edge = TopoDS::Edge(edges.FindKey(i));
        if (!o->n[flags + i - 1] && BRep_Tool::Degenerated(edge))
          o->n[flags + i - 1] = 2;
        edge_record(edge, o);
      }
    });
  }

  long long dk_solid_count(const TopoDS_Shape* s)
  {
    long long count = 0;
    for (TopExp_Explorer e(*s, TopAbs_SOLID); e.More(); e.Next())
      ++count;
    return count;
  }

  TopoDS_Shape* dk_solid(const TopoDS_Shape* s, long long index)
  {
    long long k = 0;
    for (TopExp_Explorer e(*s, TopAbs_SOLID); e.More(); e.Next(), ++k)
      if (k == index)
        return new TopoDS_Shape(e.Current());
    return nullptr;
  }

  // Exact hidden lines. n: number of visible polylines, of hidden, of smooth visible; then points in each. f: x y ...
  bool dk_hlr(const TopoDS_Shape* s, const double* eye, const double* right, double deflection, bool tangent, Out* o)
  {
    return guard(o, [&] {
      occ::handle<HLRBRep_Algo> algo = new HLRBRep_Algo();
      algo->Add(*s);
      algo->Projector(HLRAlgo_Projector(gp_Ax2(gp_Pnt(0, 0, 0), dir(eye), dir(right))));
      algo->Update();
      algo->Hide();
      HLRBRep_HLRToShape r(algo);
      o->n = {0, 0, 0};
      long long v = polylines(r.VCompound(), deflection, o);
      v += polylines(r.OutLineVCompound(), deflection, o);
      long long h = polylines(r.HCompound(), deflection, o);
      h += polylines(r.OutLineHCompound(), deflection, o);
      const long long t = tangent ? polylines(r.Rg1LineVCompound(), deflection, o) : 0;
      o->n[0] = v; o->n[1] = h; o->n[2] = t;
    });
  }

  bool dk_mesh(const TopoDS_Shape* s, double deflection, double angular, Out* o)
  {
    return guard(o, [&] { BRepMesh_IncrementalMesh(*s, deflection, false, angular, true); });
  }

  // Fast hidden lines from the mesh. n: visible, hidden, smooth visible segments. f: x0 y0 x1 y1 ...
  bool dk_hlr_poly(const TopoDS_Shape* s, const double* eye, const double* right, bool tangent, Out* o)
  {
    return guard(o, [&] {
      occ::handle<HLRBRep_PolyAlgo> algo = new HLRBRep_PolyAlgo();
      algo->Load(*s);
      algo->Projector(HLRAlgo_Projector(gp_Ax2(gp_Pnt(0, 0, 0), dir(eye), dir(right))));
      algo->Update();
      HLRBRep_PolyHLRToShape r;
      r.Update(algo);
      long long v = segments(r.VCompound(), o);
      v += segments(r.OutLineVCompound(), o);
      long long h = segments(r.HCompound(), o);
      h += segments(r.OutLineHCompound(), o);
      const long long t = tangent ? segments(r.Rg1LineVCompound(), o) : 0;
      o->n = {v, h, t};
    });
  }

  // Triangles of the mesh, nine numbers each, wound so that the normal points out of the part.
  bool dk_triangles(const TopoDS_Shape* s, Out* o)
  {
    return guard(o, [&] {
      for (TopExp_Explorer e(*s, TopAbs_FACE); e.More(); e.Next())
      {
        const TopoDS_Face face = TopoDS::Face(e.Current());
        TopLoc_Location   loc;
        const auto        mesh = BRep_Tool::Triangulation(face, loc);
        if (mesh.IsNull())
          continue;
        const gp_Trsf t    = loc.Transformation();
        const bool    flip = face.Orientation() == TopAbs_REVERSED;
        for (int i = 1; i <= mesh->NbTriangles(); ++i)
        {
          int a, b, c;
          mesh->Triangle(i).Get(a, b, c);
          if (flip)
            std::swap(b, c);
          put(o, mesh->Node(a).Transformed(t));
          put(o, mesh->Node(b).Transformed(t));
          put(o, mesh->Node(c).Transformed(t));
        }
      }
    });
  }

  TopoDS_Shape* dk_half_space(const double* at, const double* d, double reach, bool towards, Out* o)
  {
    TopoDS_Shape* made = nullptr;
    guard(o, [&] { made = new TopoDS_Shape(half_space(pnt(at), dir(d), reach, towards)); });
    return made;
  }

  TopoDS_Shape* dk_box(const double* origin, const double* z, const double* x, double dx, double dy, double dz, Out* o)
  {
    TopoDS_Shape* made = nullptr;
    guard(o, [&] { made = new TopoDS_Shape(BRepPrimAPI_MakeBox(gp_Ax2(pnt(origin), dir(z), dir(x)), dx, dy, dz).Solid()); });
    return made;
  }

  // op 0 cut, 1 common, 2 fuse and tidy (faces and edges that continue each other become one)
  TopoDS_Shape* dk_boolean(const TopoDS_Shape* a, const TopoDS_Shape* b, int op, Out* o)
  {
    TopoDS_Shape* made = nullptr;
    guard(o, [&] {
      TopoDS_Shape r;
      if (op == 0)
      {
        BRepAlgoAPI_Cut x(*a, *b);
        x.Build();
        if (x.IsDone())
          r = x.Shape();
      }
      else if (op == 1)
      {
        BRepAlgoAPI_Common x(*a, *b);
        x.Build();
        if (x.IsDone())
          r = x.Shape();
      }
      else
      {
        BRepAlgoAPI_Fuse x(*a, *b);
        x.SetFuzzyValue(1e-5);
        x.Build();
        if (x.IsDone())
        {
          ShapeUpgrade_UnifySameDomain tidy(x.Shape(), true, true, true);
          tidy.Build();
          r = tidy.Shape();
        }
      }
      if (r.IsNull())
        o->err = "the solids could not be combined";
      else
        made = new TopoDS_Shape(r);
    });
    return made;
  }

  // Turned by angle (radians) about the axis through at, then moved by offset.
  TopoDS_Shape* dk_moved(const TopoDS_Shape* s, const double* at, const double* axis, double angle, const double* offset, Out* o)
  {
    TopoDS_Shape* made = nullptr;
    guard(o, [&] {
      gp_Trsf turn, move;
      if (angle != 0.0)
        turn.SetRotation(gp_Ax1(pnt(at), dir(axis)), angle);
      move.SetTranslation(gp_Vec(offset[0], offset[1], offset[2]));
      made = new TopoDS_Shape(BRepBuilderAPI_Transform(*s, move.Multiplied(turn), true).Shape());
    });
    return made;
  }

  TopoDS_Shape* dk_compound(const TopoDS_Shape* const* parts, size_t count, Out* o)
  {
    TopoDS_Shape* made = nullptr;
    guard(o, [&] {
      TopoDS_Compound c;
      BRep_Builder    b;
      b.MakeCompound(c);
      for (size_t i = 0; i < count; ++i)
        b.Add(c, *parts[i]);
      made = new TopoDS_Shape(c);
    });
    return made;
  }

  // Boundary loops of face number (1-based). n: points in each ring, negative for the outer one. f: x y z ...
  bool dk_face_loops(const TopoDS_Shape* s, long long number, Out* o)
  {
    return guard(o, [&] {
      ShapeMap faces;
      TopExp::MapShapes(*s, TopAbs_FACE, faces);
      const TopoDS_Face face  = TopoDS::Face(faces.FindKey((int)number));
      const TopoDS_Wire outer = BRepTools::OuterWire(face);
      for (TopExp_Explorer e(face, TopAbs_WIRE); e.More(); e.Next())
      {
        const TopoDS_Wire   wire = TopoDS::Wire(e.Current());
        std::vector<gp_Pnt> ring;
        for (BRepTools_WireExplorer w(wire, face); w.More(); w.Next())
        {
          const TopoDS_Edge edge = w.Current();
          try
          {
            BRepAdaptor_Curve   c(edge);
            const double        u0 = c.FirstParameter(), u1 = c.LastParameter();
            const int           n = c.GetType() == GeomAbs_Line ? 1 : 32;
            std::vector<gp_Pnt> seg;
            for (int k = 0; k <= n; ++k)
              seg.push_back(c.Value(u0 + (u1 - u0) * k / n));
            if (edge.Orientation() == TopAbs_REVERSED)
              std::reverse(seg.begin(), seg.end());
            ring.insert(ring.end(), seg.begin() + (ring.empty() ? 0 : 1), seg.end());
          }
          catch (...)
          {
          }
        }
        if (ring.size() < 3)
          continue;
        for (const gp_Pnt& p : ring)
          put(o, p);
        o->n.push_back(wire.IsSame(outer) ? -(long long)ring.size() : (long long)ring.size());
      }
    });
  }

  BRepClass3d_SolidClassifier* dk_classifier(const TopoDS_Shape* s, Out* o)
  {
    BRepClass3d_SolidClassifier* made = nullptr;
    guard(o, [&] { made = new BRepClass3d_SolidClassifier(*s); });
    return made;
  }
  void dk_classifier_free(BRepClass3d_SolidClassifier* c) { delete c; }
  // 0 inside, 1 outside, 2 on the surface, 3 unknown
  int dk_classify(BRepClass3d_SolidClassifier* c, const double* p, double tol)
  {
    int state = 3;
    guard(nullptr, [&] {
      c->Perform(pnt(p), tol);
      state = (int)c->State();
    });
    return state;
  }
}
