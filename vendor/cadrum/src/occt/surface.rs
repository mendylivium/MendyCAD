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

impl Face {
	/// Does this face close on itself along `edge`?
	pub fn is_seam(&self, edge: &Edge) -> bool {
		ffi::edge_is_seam(&edge.inner, &self.inner)
	}
}
