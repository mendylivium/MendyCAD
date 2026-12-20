//! Mendy CAD additions to cadrum: open surfaces, face removal, wrapping.

use super::edge::{wires_from_edges, Edge};
use super::face::Face;
use super::ffi;
use super::solid::Solid;
use crate::common::error::Error;
use glam::DVec3;

type Faces = cxx::UniquePtr<cxx::CxxVector<ffi::TopoDS_Face>>;

impl Solid {
	/// Open surfaces, one per chain of `profile`. They are carried as `Solid`s for
	/// display and picking, but have no volume and cannot be used in booleans.
	pub fn extrude_surface<'a>(profile: impl IntoIterator<Item = &'a Edge>, dir: DVec3) -> Result<Vec<Solid>, Error> {
		let made = wires_from_edges(profile).and_then(|w| ffi::make_surface_prism(&w, dir.x, dir.y, dir.z)).map_err(|e| Error::Extrude(e.what().into()))?;
		Ok(Solid::from_ffi(&made, &Default::default(), &[]))
	}

	/// The faces with these ids are left out; what remains may be open.
	pub fn without_faces(&self, ids: &[u64]) -> Result<Vec<Solid>, Error> {
		let made = ffi::remove_faces(self.inner(), &self.pick_faces(ids)).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(Solid::from_ffi(&made, &Default::default(), &[]))
	}

	/// The faces with these ids are removed and their neighbours extended to meet.
	pub fn heal_faces(&self, ids: &[u64]) -> Result<Vec<Solid>, Error> {
		let made = ffi::heal_faces(self.inner(), &self.pick_faces(ids)).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(Solid::from_ffi(&made, &Default::default(), &[]))
	}

	/// The same solid once more. Unlike `clone` this copies no geometry: both share it.
	pub fn share(&self) -> Solid {
		Solid::new(ffi::solid_share(self.inner()), self.colormap().clone(), Default::default())
	}

	/// Do the two share their geometry, and lie in the same place?
	pub fn is_same(&self, other: &Solid) -> bool {
		ffi::solid_same(self.inner(), other.inner())
	}

	/// Is this a real solid rather than a carried surface?
	pub fn is_closed(&self) -> bool {
		ffi::solid_is_closed(self.inner())
	}

	/// Volume and center of mass, like `volume` and `center` but in one go and on all cores.
	pub fn volume_and_center(&self) -> (f64, DVec3) {
		let mut v = [0.0; 4];
		match ffi::solid_quick(self.inner(), &mut v) {
			Ok(()) => (v[0], DVec3::new(v[1], v[2], v[3])),
			Err(_) => (self.volume(), self.center()),
		}
	}

	/// Area and center of every face, in the order of `iter_face`.
	pub fn face_properties(&self) -> Vec<(f64, DVec3)> {
		let mut all = ffi::face_vec_new();
		for f in self.iter_face() {
			ffi::face_vec_push(all.pin_mut(), &f.inner);
		}
		let mut v = vec![0.0; 4 * all.len()];
		match ffi::faces_quick(&all, &mut v) {
			Ok(()) => v.chunks_exact(4).map(|c| (c[0], DVec3::new(c[1], c[2], c[3]))).collect(),
			Err(_) => self.iter_face().map(|f| (f.area(), f.center())).collect(),
		}
	}

	/// The same for the faces `keep` takes only (None for the others), still
	/// in the order of `iter_face`: finding one face among thousands need
	/// not measure them all.
	pub fn face_properties_where(&self, keep: impl Fn(&Face) -> bool) -> Vec<Option<(f64, DVec3)>> {
		let mut all = ffi::face_vec_new();
		let mut which = vec![];
		for f in self.iter_face() {
			let k = keep(f);
			which.push(k);
			if k {
				ffi::face_vec_push(all.pin_mut(), &f.inner);
			}
		}
		let mut v = vec![0.0; 4 * all.len()];
		let got: Vec<(f64, DVec3)> = match ffi::faces_quick(&all, &mut v) {
			Ok(()) => v.chunks_exact(4).map(|c| (c[0], DVec3::new(c[1], c[2], c[3]))).collect(),
			Err(_) => self.iter_face().zip(&which).filter(|x| *x.1).map(|(f, _)| (f.area(), f.center())).collect(),
		};
		let mut got = got.into_iter();
		which.into_iter().map(|k| if k { got.next() } else { None }).collect()
	}

	/// Volume, area, center of mass, and second moments about the world origin. Unlike
	/// `volume` and the like this is exact for splines too, but slower.
	pub fn mass(&self) -> Result<(f64, f64, DVec3, [[f64; 3]; 3]), Error> {
		let mut v = [0.0; 11];
		ffi::solid_mass(self.inner(), &mut v).map_err(|e| Error::Sew(e.what().into()))?;
		let [volume, area, x, y, z, xx, yy, zz, xy, xz, yz] = v;
		// OCCT gives them about the center of mass.
		let (a, b, c) = (xy - volume * x * y, xz - volume * x * z, yz - volume * y * z);
		let m = [[xx + volume * (y * y + z * z), a, b], [a, yy + volume * (x * x + z * z), c], [b, c, zz + volume * (x * x + y * y)]];
		Ok((volume, area, DVec3::new(x, y, z), m))
	}

	/// Solid between cylinders of radius `r1` and `r2`, bounded by a closed loop. `data`
	/// holds, per piece of the loop, a point count and that many (angle, height) pairs.
	pub fn wrapped(origin: DVec3, axis_z: DVec3, axis_x: DVec3, r1: f64, r2: f64, data: &[f64]) -> Result<Solid, Error> {
		let (o, z, x) = (origin, axis_z, axis_x);
		let made = ffi::make_wrapped(o.x, o.y, o.z, z.x, z.y, z.z, x.x, x.y, x.z, r1, r2, data).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(Solid::new(made, Default::default(), Default::default()))
	}

	/// Like [`wrapped`](Self::wrapped) on a cone, from `t1` to `t2` away from it along its
	/// normals. The pairs are the cone's own parameters.
	#[allow(clippy::too_many_arguments)]
	pub fn wrapped_cone(origin: DVec3, axis_z: DVec3, axis_x: DVec3, radius: f64, semi: f64, t1: f64, t2: f64, data: &[f64]) -> Result<Solid, Error> {
		let (o, z, x) = (origin, axis_z, axis_x);
		let made = ffi::make_wrapped_cone(o.x, o.y, o.z, z.x, z.y, z.z, x.x, x.y, x.z, radius, semi, t1, t2, data).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(Solid::new(made, Default::default(), Default::default()))
	}

	/// Round or bevel edges of an open surface.
	pub fn surface_fillet<'a>(&self, radius: f64, chamfer: bool, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
		let mut v = ffi::edge_vec_new();
		for e in edges {
			ffi::edge_vec_push(v.pin_mut(), &e.inner);
		}
		let made = ffi::surface_fillet(self.inner(), &v, radius, chamfer).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(Solid::new(made, Default::default(), Default::default()))
	}

	/// What lies between an open surface and the one at this distance from it.
	pub fn thicken(&self, thickness: f64) -> Result<Vec<Solid>, Error> {
		let made = ffi::thicken(self.inner(), thickness).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(Solid::from_ffi(&made, &Default::default(), &[]))
	}

	/// A body made of triangles, whose flat parts become one face each. Open if the
	/// triangles do not enclose a space. `points` are coordinates, three for each.
	/// A solid from its boundary given as numbers: see make_brep_body in
	/// surface.cpp for the layout of the edges and faces.
	pub fn from_boundary(vertices: &[f64], edge_data: &[f64], edge_at: &[u32], face_data: &[f64], face_at: &[u32], tolerance: f64) -> Result<Vec<Solid>, Error> {
		let made = ffi::make_brep_body(vertices, edge_data, edge_at, face_data, face_at, tolerance).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(Solid::from_ffi(&made, &Default::default(), &[]))
	}

	pub fn from_triangles(points: &[f64], triangles: &[u32]) -> Result<Vec<Solid>, Error> {
		let made = ffi::make_mesh_body(points, triangles).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(Solid::from_ffi(&made, &Default::default(), &[]))
	}

	fn pick_faces(&self, ids: &[u64]) -> Faces {
		let mut v = ffi::face_vec_new();
		for f in self.iter_face().filter(|f| ids.contains(&f.id())) {
			ffi::face_vec_push(v.pin_mut(), &f.inner);
		}
		v
	}
}

type Made = Result<cxx::UniquePtr<cxx::CxxVector<ffi::TopoDS_Solid>>, cxx::Exception>;

fn solids(made: Made) -> Result<Vec<Solid>, Error> {
	let made = made.map_err(|e| Error::Sew(e.what().into()))?;
	Ok(Solid::from_ffi(&made, &Default::default(), &[]))
}

fn edge_vec<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> cxx::UniquePtr<cxx::CxxVector<ffi::TopoDS_Edge>> {
	let mut v = ffi::edge_vec_new();
	for e in edges {
		ffi::edge_vec_push(v.pin_mut(), &e.inner);
	}
	v
}

fn body_vec<'a>(bodies: impl IntoIterator<Item = &'a Solid>) -> cxx::UniquePtr<cxx::CxxVector<ffi::TopoDS_Solid>> {
	let mut v = ffi::shape_vec_new();
	for s in bodies {
		ffi::shape_vec_push(v.pin_mut(), s.inner());
	}
	v
}

/// Surfaces; see more.cpp. Each of them is carried as an open `Solid`.
impl Solid {
	pub fn surf_revolve<'a>(profile: impl IntoIterator<Item = &'a Edge>, o: DVec3, d: DVec3, angle: f64) -> Result<Vec<Solid>, Error> {
		solids(wires_from_edges(profile).and_then(|w| ffi::surf_revolve(&w, &[o.x, o.y, o.z, d.x, d.y, d.z], angle)))
	}
	pub fn surf_sweep<'a>(profile: impl IntoIterator<Item = &'a Edge>, spine: impl IntoIterator<Item = &'a Edge>, up: DVec3) -> Result<Vec<Solid>, Error> {
		solids(wires_from_edges(profile).and_then(|p| wires_from_edges(spine).and_then(|s| ffi::surf_sweep(&p, &s, up.x, up.y, up.z))))
	}
	/// Through one chain after the other.
	pub fn surf_loft(sections: &[Vec<Edge>], ruled: bool) -> Result<Vec<Solid>, Error> {
		let all = wires_of(sections)?;
		solids(ffi::surf_loft(&all, ruled))
	}
	/// Through curves of two directions that cross each other.
	pub fn surf_network(one: &[Vec<Edge>], two: &[Vec<Edge>]) -> Result<Vec<Solid>, Error> {
		let (a, b) = (wires_of(one)?, wires_of(two)?);
		solids(ffi::surf_network(&a, &b))
	}
	pub fn surf_planar<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_planar(&edge_vec(edges)))
	}
	pub fn surf_fill<'a>(edges: impl IntoIterator<Item = &'a Edge>, around: &[Solid], tangent: bool, height: f64) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_fill(&edge_vec(edges), &body_vec(around), tangent, height))
	}
	pub fn surf_offset(&self, faces: &[u64], by: f64) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_offset(&self.pick_faces(faces), by))
	}
	/// 0: square to the faces, 1: going on from them, 2: along `dir`.
	pub fn surf_ruled<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, length: f64, mode: u32, dir: DVec3) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_ruled(self.inner(), &edge_vec(edges), length, mode, dir.x, dir.y, dir.z))
	}
	pub fn surf_extend<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, length: f64) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_extend(self.inner(), &edge_vec(edges), length))
	}
	pub fn surf_knit(bodies: &[Solid], tolerance: f64) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_knit(&body_vec(bodies), tolerance))
	}
	/// What lies in front of the tool (outside of it, if it is closed), or the other part.
	pub fn surf_trim(&self, tool: &Solid, other: bool) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_trim(self.inner(), tool.inner(), other))
	}
	pub fn surf_cut(&self, tool: &Solid, other: bool) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_cut(self.inner(), tool.inner(), other))
	}
	pub fn surf_untrim(&self, faces: &[u64], holes_only: bool) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_untrim(self.inner(), &self.pick_faces(faces), holes_only))
	}
	/// All it is divided into.
	pub fn surf_pieces(&self, tools: &[Solid]) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_pieces(self.inner(), &body_vec(tools)))
	}
	/// A face pushed out here and there, its rim staying as it is. Seven numbers each: the
	/// place in its parameters, from 0 to 1, how far, how widely, and a point on the face
	/// that, unless NaN, gives the place instead.
	pub fn freeform(&self, face: u64, bumps: &[f64]) -> Result<Vec<Solid>, Error> {
		solids(ffi::freeform(self.inner(), &self.pick_faces(&[face]), bumps))
	}
	/// Draft: the faces turned by `angle` (radians) about where they meet the
	/// neutral plane (`point`, `normal`), away from `pull`.
	pub fn draft_faces(&self, faces: &[u64], pull: DVec3, point: DVec3, normal: DVec3, angle: f64) -> Result<Vec<Solid>, Error> {
		let n = [pull.x, pull.y, pull.z, point.x, point.y, point.z, normal.x, normal.y, normal.z, angle];
		solids(ffi::draft_faces(self.inner(), &self.pick_faces(faces), &n))
	}
	/// Split Line: the faces (all of them if none are given) divided where the
	/// surface `tool` crosses them.
	pub fn split_faces(&self, faces: &[u64], tool: &Solid) -> Result<Vec<Solid>, Error> {
		solids(ffi::split_faces(self.inner(), &self.pick_faces(faces), tool.inner()))
	}
	/// The shortest distance to another body, and the points on each where it is.
	pub fn distance_to(&self, other: &Solid) -> Result<(f64, DVec3, DVec3), Error> {
		let mut p = [0.0; 6];
		let d = ffi::solid_distance(self.inner(), other.inner(), &mut p).map_err(|e| Error::Sew(e.what().into()))?;
		Ok((d, DVec3::new(p[0], p[1], p[2]), DVec3::new(p[3], p[4], p[5])))
	}
	/// The way out of the body where it comes nearest to `p` (faces around an
	/// edge or a vertex averaged), and how far that place is.
	pub fn normal_near(&self, p: DVec3) -> Result<(f64, DVec3), Error> {
		let mut n = [0.0; 3];
		let d = ffi::normal_near(self.inner(), &[p.x, p.y, p.z], &mut n).map_err(|e| Error::Sew(e.what().into()))?;
		Ok((d, DVec3::new(n[0], n[1], n[2])))
	}
	/// Projected Curve: the edges carried along `dir` onto the faces of this body.
	pub fn project_edges<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, faces: &[u64], dir: DVec3) -> Result<Vec<Edge>, Error> {
		let made = ffi::project_edges(&edge_vec(edges), &self.pick_faces(faces), dir.x, dir.y, dir.z).map_err(|e| Error::Sew(e.what().into()))?;
		Ok(made.iter().map(|e| Edge { inner: ffi::clone_edge_handle(e) }).collect())
	}
	/// Move Face (Offset): the faces moved along their normals by `by`, the faces
	/// around them following.
	pub fn offset_faces(&self, faces: &[u64], by: f64) -> Result<Vec<Solid>, Error> {
		solids(ffi::offset_faces(self.inner(), &self.pick_faces(faces), by))
	}
	pub fn surf_prism(&self, by: DVec3) -> Result<Vec<Solid>, Error> {
		solids(ffi::surf_prism(self.inner(), by.x, by.y, by.z))
	}
	/// Does OCCT find it sound (BRepCheck)?
	pub fn is_valid(&self) -> bool {
		ffi::solid_valid(self.inner())
	}
	/// It mended (ShapeFix), if that gives sound solids.
	pub fn fixed(&self) -> Result<Vec<Solid>, Error> {
		solids(ffi::solid_fixed(self.inner()))
	}
	/// Points all over it.
	pub fn points_on(&self) -> Vec<DVec3> {
		ffi::points_on(self.inner()).map(|v| v.chunks_exact(3).map(|p| DVec3::new(p[0], p[1], p[2])).collect()).unwrap_or_default()
	}
	pub fn surf_plane(o: DVec3, n: DVec3, size: f64) -> Result<Solid, Error> {
		solids(ffi::surf_plane(o.x, o.y, o.z, n.x, n.y, n.z, size)).map(|mut v| v.remove(0))
	}
	/// 0 bend, 1 twist, 2 taper, 3 stretch. `n`: origin, x, z (nine numbers), then the
	/// planes it happens between, the one that stays, and the amount.
	/// 4 larger or smaller along x, y and z: three factors instead of the planes.
	pub fn flex(&self, kind: u32, n: &[f64; 15]) -> Result<Vec<Solid>, Error> {
		solids(ffi::flex(self.inner(), kind, n))
	}
	/// 0 point: the point, the push (a vector), the radius and the stiffness power.
	/// 1 curve to curve: the radius, the power, the spacing of the samples, then
	/// pairs of samples, six numbers each: where a curve is and where it goes.
	pub fn deform(&self, kind: u32, n: &[f64]) -> Result<Vec<Solid>, Error> {
		solids(ffi::deform(self.inner(), kind, n))
	}
}

fn wires_of(sections: &[Vec<Edge>]) -> Result<cxx::UniquePtr<cxx::CxxVector<ffi::TopoDS_Wire>>, Error> {
	let mut all = ffi::wire_vec_new();
	for s in sections {
		let w = wires_from_edges(s).map_err(|e| Error::Sew(e.what().into()))?;
		if w.len() != 1 {
			return Err(Error::Sew("a curve is not one chain".into()));
		}
		for w in w.iter() {
			ffi::wire_vec_push(all.pin_mut(), w);
		}
	}
	Ok(all)
}

impl Edge {
	/// The same edge once more, so that it can still be found on its body.
	pub fn share(&self) -> Edge {
		Edge { inner: ffi::clone_edge_handle(&self.inner) }
	}
}

impl Face {
	/// Does this face close on itself along `edge`?
	pub fn is_seam(&self, edge: &Edge) -> bool {
		ffi::edge_is_seam(&edge.inner, &self.inner)
	}
}
