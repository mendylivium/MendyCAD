//! Operations on the edges and faces a solid already has.

use crate::api::*;
use crate::blend::{self, Cut};
use crate::make::Piece;
use crate::moved::{self, To};
use crate::curve::Curve;
use crate::math::Frame;
use crate::sheets;
use crate::skin;
use crate::surf::Surf;
use crate::sweep::{self, Turning};
use crate::topo::{Body, E, F};
use glam::DVec3;
use std::collections::HashSet;
use std::sync::Arc;

impl Solid {
    fn own(&self, e: &Edge) -> Option<E> {
        self.body.edges().into_iter().find(|x| x.id == e.e.id)
    }
    fn blended(&self, cuts: Vec<(E, Cut)>) -> Result<Solid, String> {
        if cuts.is_empty() {
            return Err("no edges".into());
        }
        if cuts.iter().any(|c| matches!(c.1, Cut::Round(a, b) | Cut::Slope(a, b) if !(a > 1e-6 && b > 1e-6))) {
            return Err("the size must be above zero".into());
        }
        let m = blend::blend(&self.body, &cuts).map_err(|e| self.up_to(&cuts, e))?;
        Ok(self.made(m.body, m.from))
    }
    /// Why a blend cannot be, with the largest size that can.
    fn up_to(&self, cuts: &[(E, Cut)], why: String) -> String {
        // (Where trying takes long the reason alone must do.)
        if cuts.len() > 6 || cuts.len() * self.body.faces.len() > 1000 {
            return why;
        }
        let of = |k: f64| -> Vec<(E, Cut)> {
            cuts.iter().map(|(e, c)| (e.clone(), match *c { Cut::Round(a, b) => Cut::Round(a * k, b * k), Cut::Slope(a, b) => Cut::Slope(a * k, b * k) })).collect()
        };
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..9 {
            let k = (lo + hi) / 2.0;
            if blend::blend(&self.body, &of(k)).is_ok() { lo = k } else { hi = k }
        }
        if lo == 0.0 {
            return why;
        }
        // Three figures, rounded down.
        let short = |x: f64| { let t = 10f64.powf(2.0 - x.log10().floor()); (x * t).floor() / t };
        let (round, sizes) = (matches!(cuts[0].1, Cut::Round(..)), cuts.iter().map(|c| match c.1 { Cut::Round(a, b) | Cut::Slope(a, b) => (a, b) }));
        let one = sizes.clone().all(|(a, b)| a == b && a == sizes.clone().next().map_or(a, |x| x.0));
        let first = sizes.clone().next().map_or(0.0, |x| x.0);
        match (one, round) {
            (true, true) => format!("{why}; the largest that fits is about {} mm", short(first * lo)),
            (true, false) => format!("{why}; the largest that fits is about {} mm", short(first * lo)),
            _ => format!("{why}; {} % of the sizes given would", (lo * 100.0).floor()),
        }
    }
    pub fn fillet_edges<'a>(&self, radius: f64, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
        self.fillet_edges_radii(edges.into_iter().map(|e| (e, radius, radius)))
    }
    /// A radius at the start and one at the end of each edge.
    pub fn fillet_edges_radii<'a>(&self, edges: impl IntoIterator<Item = (&'a Edge, f64, f64)>) -> Result<Solid, Error> {
        let cuts = edges.into_iter().map(|(e, a, b)| self.own(e).map(|e| (e, Cut::Round(a, b))).ok_or("an edge of another body"));
        let cuts = cuts.collect::<Result<_, _>>().map_err(|e| Error::Fillet(e.into()))?;
        self.blended(cuts).map_err(Error::Fillet)
    }
    pub fn chamfer_edges<'a>(&self, distance: f64, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
        self.chamfer_edges_two(distance, distance, false, false, edges)
    }
    /// Two distances, or (`angle`) a distance and an angle in radians; the
    /// first is on the face that comes first in the body, with `flip` on the
    /// other.
    pub fn chamfer_edges_two<'a>(&self, d1: f64, d2: f64, angle: bool, flip: bool, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
        let uses = self.body.uses();
        let (mut cuts, mut smooth) = (vec![], false);
        for e in edges {
            let e = self.own(e).ok_or_else(|| Error::Chamfer("an edge of another body".into()))?;
            let Some(s) = blend::seam(&self.body, &uses, &e) else {
                smooth = true;
                continue;
            };
            let at = |i: usize| self.body.faces.iter().position(|f| Arc::ptr_eq(f, &s.f[i]));
            let second = if angle {
                // The corner between the two faces, on the material's side or
                // the empty one, whichever is below half a turn.
                let p = e.mid();
                let c = s.f[0].normal(p).angle_between(s.f[1].normal(p));
                let inner = std::f64::consts::PI - c;
                let far = (inner + d2).sin();
                if inner + d2 >= std::f64::consts::PI || far < 1e-9 {
                    return Err(Error::Chamfer("the angle is too large for these faces".into()));
                }
                d1 * d2.sin() / far
            } else {
                d2
            };
            let first = at(0) < at(1);
            cuts.push((e, if first != flip { Cut::Slope(d1, second) } else { Cut::Slope(second, d1) }));
        }
        if cuts.is_empty() && smooth {
            return Err(Error::Chamfer("the faces go on smoothly there: there is no edge to work on".into()));
        }
        self.blended(cuts).map_err(Error::Chamfer)
    }

    fn ids<'a>(faces: impl IntoIterator<Item = &'a Face>) -> HashSet<u64> {
        faces.into_iter().map(|f| f.f.id).collect()
    }
    /// Each piece of a body made from this one, as a solid of its own.
    pub(crate) fn pieces(&self, body: Body, from: Vec<[u64; 2]>) -> Vec<Solid> {
        let (closed, open): (Vec<Body>, Vec<Body>) = body.shells().into_iter().map(|s| Body::new(s.into_iter().map(|i| body.faces[i].clone()).collect())).partition(|b| b.closed());
        let closed = Body::new(closed.into_iter().flat_map(|b| b.faces).collect());
        let solids = if closed.faces.is_empty() { vec![] } else { closed.solids() };
        solids.into_iter().chain(open).map(|b| self.made(b, from.clone())).collect()
    }
    /// Hollowed to walls of this thickness, inward if it is negative; the
    /// open faces go.
    pub fn shell<'a>(&self, thickness: f64, open: impl IntoIterator<Item = &'a Face>) -> Result<Solid, Error> {
        let open = Self::ids(open);
        let m = moved::shell(&self.body, thickness, &|f| open.contains(&f.id)).map_err(Error::Shell)?;
        Ok(self.made(m.body, m.from))
    }
    /// Faces moved along their normals, the faces around them following.
    pub fn offset<'a>(&self, by: f64, faces: impl IntoIterator<Item = &'a Face>) -> Result<Solid, Error> {
        let faces = Self::ids(faces);
        let m = moved::grown(&self.body, by, &|f| !faces.contains(&f.id)).map_err(Error::Offset)?;
        Ok(self.made(m.body, m.from))
    }
    pub fn offset_faces(&self, faces: &[u64], by: f64) -> Result<Vec<Solid>, Error> {
        let m = moved::grown(&self.body, by, &|f| !faces.contains(&f.id)).map_err(Error::Offset)?;
        Ok(self.pieces(m.body, m.from))
    }
    /// Draft: the faces turned by an angle (radians) about where they meet
    /// the neutral plane, away from the pull.
    pub fn draft_faces(&self, faces: &[u64], pull: DVec3, point: DVec3, normal: DVec3, angle: f64) -> Result<Vec<Solid>, Error> {
        let m = moved::draft(&self.body, &|f| faces.contains(&f.id), pull, point, normal, angle).map_err(Error::Validation)?;
        Ok(self.pieces(m.body, m.from))
    }
    /// The faces taken away; what is left may be open.
    pub fn without_faces(&self, ids: &[u64]) -> Result<Vec<Solid>, Error> {
        let left: Vec<F> = self.body.faces.iter().filter(|f| !ids.contains(&f.id)).cloned().collect();
        if left.is_empty() {
            return Err(Error::Validation("no face is left".into()));
        }
        let from = left.iter().map(|f| [f.id, f.id]).collect();
        Ok(self.pieces(Body::new(left), from))
    }
    /// The faces taken away, and those around them made to meet.
    pub fn heal_faces(&self, ids: &[u64]) -> Result<Vec<Solid>, Error> {
        let to: Vec<To> = self.body.faces.iter().map(|f| if ids.contains(&f.id) { To::Gone } else { To::Same }).collect();
        let m = moved::change(&self.body, &to).or_else(|e| crate::mend::closed_up(&self.body, ids).map_err(|_| e)).map_err(Error::Validation)?;
        Ok(self.pieces(m.body, m.from))
    }
}

// ---------- through sections ----------

/// Each section's edges in order, and whether it closes.
fn sections<'a>(s: impl IntoIterator<Item = Vec<&'a Edge>>) -> Result<Vec<(Vec<Piece>, bool)>, String> {
    s.into_iter()
        .map(|e| {
            let p: Vec<Piece> = e.into_iter().map(Edge::piece).collect();
            let mut c = crate::make::chains(&p, 1e-5);
            if c.len() != 1 {
                return Err(format!("a section is {} chains of edges, not one", c.len()));
            }
            let (l, closed) = c.remove(0);
            Ok((l.iter().map(|c| if c.fwd { Piece::of(&c.e) } else { Piece::of(&c.e).turned() }).collect(), closed))
        })
        .collect()
}

/// The chains some edges make, each with whether it closes.
pub(crate) fn chained<'a>(e: impl IntoIterator<Item = &'a Edge>) -> Vec<(Vec<Piece>, bool)> {
    let p: Vec<Piece> = e.into_iter().map(Edge::piece).collect();
    crate::make::chains(&p, 1e-5).into_iter().map(|(l, closed)| (l.iter().map(|c| if c.fwd { Piece::of(&c.e) } else { Piece::of(&c.e).turned() }).collect(), closed)).collect()
}

fn path<'a>(e: impl IntoIterator<Item = &'a Edge>) -> Result<(Vec<Piece>, bool), String> {
    let mut c = chained(e);
    if c.len() != 1 {
        return Err(format!("the path is {} chains, not one", c.len()));
    }
    Ok(c.remove(0))
}

fn turning(o: ProfileOrient<'_>) -> Result<Turning, String> {
    Ok(match o {
        ProfileOrient::Fixed => Turning::None,
        ProfileOrient::Torsion => Turning::With,
        ProfileOrient::Up(u) => u.try_normalize().map_or(Turning::With, Turning::About),
        ProfileOrient::Auxiliary(_) => return Err("a path beside the path is not in this kernel".into()),
    })
}

impl Solid {
    /// Through closed sections, smoothly or (`ruled`) straight from one to
    /// the next.
    pub fn loft<'a, I: IntoIterator<Item = &'a Edge>, S: IntoIterator<Item = I>>(s: S, ruled: bool) -> Result<Solid, Error> {
        let go = || -> Result<Body, String> {
            let (s, round) = skin::matched(sections(s.into_iter().map(|s| s.into_iter().collect()))?)?;
            skin::lofted(&s, round, ruled, [None; 2])
        };
        Ok(go().map_err(Error::Loft)?.into())
    }
    /// The same, perhaps from a point or to one.
    pub fn loft_tips(s: &[Vec<Edge>], ruled: bool, start: Option<DVec3>, end: Option<DVec3>) -> Result<Solid, Error> {
        let go = || -> Result<Body, String> {
            let (s, round) = skin::matched(sections(s.iter().map(|s| s.iter().collect()))?)?;
            skin::lofted(&s, round, ruled, [start, end])
        };
        Ok(go().map_err(Error::Loft)?.into())
    }
    /// The wall between two lofts, the second within the first.
    pub fn thin_loft(outer: &[Vec<Edge>], inner: &[Vec<Edge>], ruled: bool, cap_ends: bool) -> Result<Solid, Error> {
        let go = || -> Result<Body, String> {
            let side = |s: &[Vec<Edge>]| Ok::<_, String>(skin::matched(sections(s.iter().map(|s| s.iter().collect()))?)?.0);
            skin::wall(&side(outer)?, &side(inner)?, ruled, cap_ends)
        };
        Ok(go().map_err(Error::Loft)?.into())
    }
    /// A body of triangles, its flat parts one face each; open if they do
    /// not enclose a space. `points` are coordinates, three for each.
    pub fn from_triangles(points: &[f64], triangles: &[u32]) -> Result<Vec<Solid>, Error> {
        let p: Vec<DVec3> = points.chunks_exact(3).map(DVec3::from_slice).collect();
        let t: Vec<[u32; 3]> = triangles.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
        Ok(vec![crate::given::triangles(&p, &t).map_err(Error::Validation)?.into()])
    }
    /// Solids from their boundary as numbers. `vertices`: x y z each. An edge
    /// begins at each of `edge_at` in `edge_data`: its kind (0 line, 1
    /// circle, 2 spline), start, end, then a line's origin, direction and
    /// length; a circle's centre, axis, reference direction and radius; a
    /// spline's degree, counts of points and knots, points and knots. So do
    /// faces: kind (0 plane, 1 cylinder, 2 cone, 3 sphere, 4 torus), is its
    /// normal the way out, origin, axis, reference direction, two numbers
    /// (radius and half angle, or major and minor radius), the count of
    /// loops, and each as its count of edges and (edge, forward) of each.
    pub fn from_boundary(vertices: &[f64], edge_data: &[f64], edge_at: &[u32], face_data: &[f64], face_at: &[u32], tolerance: f64) -> Result<Vec<Solid>, Error> {
        let b = crate::given::boundary(vertices, edge_data, edge_at, face_data, face_at, tolerance).map_err(Error::Validation)?;
        let s: Solid = b.into();
        let v = s.pieces(s.body.clone(), vec![]);
        v.iter().map(Solid::clean).collect()
    }
    /// A closed profile along a path.
    pub fn sweep<'a, 'b>(profile: impl IntoIterator<Item = &'a Edge>, spine: impl IntoIterator<Item = &'b Edge>, orient: ProfileOrient<'_>) -> Result<Solid, Error> {
        let go = || -> Result<Body, String> {
            let (p, closed) = path(spine)?;
            sweep::sweep(&crate::api::profile_faces(profile)?, &p, closed, turning(orient)?)
        };
        Ok(go().map_err(Error::Sweep)?.into())
    }
    pub fn surf_sweep<'a>(profile: impl IntoIterator<Item = &'a Edge>, spine: impl IntoIterator<Item = &'a Edge>, up: DVec3) -> Result<Vec<Solid>, Error> {
        let go = || -> Result<Vec<Solid>, String> {
            let (p, closed) = path(spine)?;
            chained(profile).iter().map(|(c, round)| Ok(sweep::surface(c, *round, &p, closed, turning(ProfileOrient::Up(up))?)?.into())).collect()
        };
        go().map_err(Error::Sweep)
    }
    /// Open surfaces, one for each chain of the profile.
    pub fn extrude_surface<'a>(profile: impl IntoIterator<Item = &'a Edge>, dir: DVec3) -> Result<Vec<Solid>, Error> {
        let (c, a, b) = Curve::line(DVec3::ZERO, dir).ok_or_else(|| Error::Extrude("no way to go".into()))?;
        let line = [Piece { c, a, b }];
        chained(profile).iter().map(|(c, round)| Ok(sweep::surface(c, *round, &line, false, Turning::None).map_err(Error::Extrude)?.into())).collect()
    }
    pub fn surf_revolve<'a>(profile: impl IntoIterator<Item = &'a Edge>, o: DVec3, d: DVec3, angle: f64) -> Result<Vec<Solid>, Error> {
        chained(profile).iter().map(|(c, round)| Ok(sweep::turned(c, *round, o, d, angle).map_err(Error::Revolve)?.into())).collect()
    }
    /// Closed loops in one plane filled.
    pub fn surf_planar<'a>(edges: impl IntoIterator<Item = &'a Edge>) -> Result<Vec<Solid>, Error> {
        Ok(crate::api::profile_faces(edges).map_err(Error::Validation)?.into_iter().map(|f| Body::new(vec![f]).into()).collect())
    }
    /// A square of a plane, this far to each side.
    pub fn surf_plane(o: DVec3, n: DVec3, size: f64) -> Result<Solid, Error> {
        if n.length() < 1e-12 || !(size > 1e-9) {
            return Err(Error::Validation("that is no plane".into()));
        }
        let f = Frame::new(o, n);
        let s = size;
        let p = [(-s, -s), (s, -s), (s, s), (-s, s)].map(|(x, y)| f.world(DVec3::new(x, y, 0.0)));
        Ok(Solid::surf_planar(&Edge::polygon(&p)?)?.remove(0))
    }
    /// An open surface through sections, closed or open ones.
    pub fn surf_loft(s: &[Vec<Edge>], ruled: bool) -> Result<Vec<Solid>, Error> {
        let go = || -> Result<Body, String> {
            let (s, round) = skin::matched(sections(s.iter().map(|s| s.iter().collect()))?)?;
            Ok(Body::new(skin::weave(&skin::loft(&s, round, ruled, [None; 2])?).faces))
        };
        Ok(vec![go().map_err(Error::Loft)?.into()])
    }
}

// ---------- points moved ----------

impl Solid {
    /// A face pushed out here and there, its rim staying as it is. Seven
    /// numbers each: the place in its parameters, from 0 to 1, how far, how
    /// widely, and a point that, unless NaN, gives the place instead.
    pub fn freeform(&self, face: u64, bumps: &[f64]) -> Result<Vec<Solid>, Error> {
        let i = self.body.faces.iter().position(|f| f.id == face).ok_or_else(|| Error::Validation("select one face".into()))?;
        let (b, from) = crate::bent::freeform(&self.body, i, bumps).map_err(Error::Validation)?;
        Ok(self.pieces(b, from))
    }
    /// Faces (all if none are given) divided where a surface crosses them.
    pub fn split_faces(&self, faces: &[u64], tool: &Solid) -> Result<Vec<Solid>, Error> {
        let only: Vec<usize> = (0..self.body.faces.len()).filter(|i| faces.is_empty() || faces.contains(&self.body.faces[*i].id)).collect();
        let (b, from) = crate::bent::split(&self.body, &tool.body, Some(&only)).map_err(Error::Validation)?;
        if b.faces.len() == self.body.faces.len() {
            return Err(Error::Validation("the sketch does not cross the faces".into()));
        }
        Ok(self.pieces(b, from))
    }
    /// 0 bend, 1 twist, 2 taper, 3 stretch. `n`: origin, x, z (nine numbers),
    /// then the planes it happens between, the one that stays, the amount,
    /// and whether faces end at each of the two planes.
    /// 4 larger or smaller along x, y and z: three factors instead of the planes.
    pub fn flex(&self, kind: u32, n: &[f64; 15]) -> Result<Vec<Solid>, Error> {
        let v = |i: usize| DVec3::from_slice(&n[i..i + 3]);
        if kind == 4 {
            let (b, from) = crate::bent::scale(&self.body, v(0), v(3), v(6), v(9)).map_err(Error::Validation)?;
            return Ok(self.pieces(b, from));
        }
        let (b, from) = crate::bent::flex(&self.body, kind, v(0), v(3), v(6), [n[9], n[10]], n[11], n[12], [n[13] != 0.0, n[14] != 0.0]).map_err(Error::Validation)?;
        Ok(self.pieces(b, from))
    }
    /// 0 point: the point, the push (a vector), the radius and the stiffness
    /// power. 1 curve to curve: the radius, the power, the spacing of the
    /// samples, then pairs of samples, six numbers each: where a curve is and
    /// where it goes.
    pub fn deform(&self, kind: u32, n: &[f64]) -> Result<Vec<Solid>, Error> {
        let (b, from) = crate::bent::deform(&self.body, kind, n).map_err(Error::Validation)?;
        Ok(self.pieces(b, from))
    }
}

// ---------- surfaces ----------

impl Solid {
    fn listed<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Vec<E>, Error> {
        let v: Option<Vec<E>> = edges.into_iter().map(|e| self.own(e)).collect();
        v.filter(|v| !v.is_empty()).ok_or_else(|| Error::Validation("an edge of another body".into()))
    }
    /// What a loop drawn on a cylinder encloses, from radius `r1` to `r2`.
    /// `data`: for each piece of it the count of its points, then those, as
    /// an angle and a height each. It goes round counterclockwise.
    pub fn wrapped(origin: DVec3, axis_z: DVec3, axis_x: DVec3, r1: f64, r2: f64, data: &[f64]) -> Result<Solid, Error> {
        let f = Frame::with_x(origin, axis_z.normalize(), axis_x);
        let s = [r1, r2].map(|r| Surf::Cylinder { f, r });
        Ok(sheets::wrapped(s, data, r1.max(1e-3)).map_err(Error::Validation)?.into())
    }
    /// The same on a cone, from `t1` to `t2` away from it. The second of each
    /// pair goes along the cone.
    #[allow(clippy::too_many_arguments)]
    pub fn wrapped_cone(origin: DVec3, axis_z: DVec3, axis_x: DVec3, radius: f64, semi: f64, t1: f64, t2: f64, data: &[f64]) -> Result<Solid, Error> {
        let z = axis_z.normalize();
        let (sin, cos) = semi.sin_cos();
        let s = [t1, t2].map(|t| Surf::Cone { f: Frame::with_x(origin - z * (t * sin), z, axis_x), r: radius + t * cos, k: sin / cos });
        let mut d = data.to_vec();
        let mut i = 0;
        while i < d.len() {
            let n = d[i] as usize;
            (0..n).for_each(|j| if let Some(v) = d.get_mut(i + 2 + 2 * j) { *v *= cos });
            i += 1 + 2 * n;
        }
        Ok(sheets::wrapped(s, &d, radius.max(1e-3)).map_err(Error::Validation)?.into())
    }
    /// Edges of an open surface rounded or beveled.
    pub fn surface_fillet<'a>(&self, radius: f64, chamfer: bool, edges: impl IntoIterator<Item = &'a Edge>) -> Result<Solid, Error> {
        if !(radius > 1e-6) {
            return Err(Error::Fillet("the size must be above zero".into()));
        }
        let cuts: Vec<(E, Cut)> = self.listed(edges)?.into_iter().map(|e| (e, if chamfer { Cut::Slope(radius, radius) } else { Cut::Round(radius, radius) })).collect();
        let (b, from) = sheets::blended(&self.body, &cuts).map_err(if chamfer { Error::Chamfer } else { Error::Fillet })?;
        Ok(self.made(b, from))
    }
    /// What lies between a surface and the one at this distance from it.
    pub fn thicken(&self, thickness: f64) -> Result<Vec<Solid>, Error> {
        Ok(sheets::thicken(&self.body, thickness).map_err(Error::Validation)?.into_iter().map(|(b, from)| self.made(b, from)).collect())
    }
    /// Through curves of two directions that cross each other.
    pub fn surf_network(one: &[Vec<Edge>], two: &[Vec<Edge>]) -> Result<Vec<Solid>, Error> {
        let go = || -> Result<Body, String> {
            let side = |s: &[Vec<Edge>]| s.iter().map(|s| Ok(path(s)?.0)).collect::<Result<Vec<_>, String>>();
            sheets::network(side(one)?, side(two)?)
        };
        Ok(vec![go().map_err(Error::Validation)?.into()])
    }
    /// A closed rim filled in, `tangent` to the faces around it. If those
    /// stand square to it, it rises like a dome: `height` (0: as it comes).
    pub fn surf_fill<'a>(edges: impl IntoIterator<Item = &'a Edge>, around: &[Solid], tangent: bool, height: f64) -> Result<Vec<Solid>, Error> {
        let rim: Vec<Piece> = edges.into_iter().map(Edge::piece).collect();
        let around: Vec<Body> = around.iter().map(|s| s.body.clone()).collect();
        Ok(vec![sheets::fill(&rim, &around, tangent, height).map_err(Error::Validation)?.into()])
    }
    /// Some of its faces as surfaces, this far along their normals.
    pub fn surf_offset(&self, faces: &[u64], by: f64) -> Result<Vec<Solid>, Error> {
        let (b, from) = sheets::offset(&self.body, faces, by).map_err(Error::Offset)?;
        Ok(self.pieces(b, from))
    }
    /// 0: square to the faces, 1: going on from them, 2: along `dir`.
    pub fn surf_ruled<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, length: f64, mode: u32, dir: DVec3) -> Result<Vec<Solid>, Error> {
        let b = sheets::ruled(&self.body, &self.listed(edges)?, length, mode, dir).map_err(Error::Validation)?;
        Ok(self.pieces(b, vec![]))
    }
    /// A surface that goes on past these of its edges.
    pub fn surf_extend<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, length: f64) -> Result<Vec<Solid>, Error> {
        let (b, from) = sheets::extended(&self.body, &self.listed(edges)?, length).map_err(Error::Validation)?;
        Ok(self.pieces(b, from))
    }
    /// Surfaces joined where their edges are no farther apart than this.
    pub fn surf_knit(bodies: &[Solid], tolerance: f64) -> Result<Vec<Solid>, Error> {
        let all: Vec<F> = bodies.iter().flat_map(|b| b.body.faces.iter().cloned()).collect();
        if all.is_empty() {
            return Err(Error::Validation("there is nothing to knit".into()));
        }
        let (b, from) = sheets::knit(&all, tolerance);
        let mut v = Solid::from(Body::default()).pieces(b, vec![]);
        for s in &mut v {
            for b in bodies {
                s.colored_as(b, &from);
            }
        }
        Ok(v)
    }
    /// What lies in front of the tool (outside of it, if it closes), or the
    /// other part.
    pub fn surf_trim(&self, tool: &Solid, other: bool) -> Result<Vec<Solid>, Error> {
        let (b, from) = sheets::trim(&self.body, &tool.body, other).map_err(Error::Validation)?;
        Ok(self.pieces(b, from))
    }
    /// The same of a solid: closed where it was cut.
    pub fn surf_cut(&self, tool: &Solid, other: bool) -> Result<Vec<Solid>, Error> {
        let (v, from) = sheets::cut(&self.body, &tool.body, other).map_err(Error::Validation)?;
        Ok(v.into_iter().map(|b| self.made(b, from.clone())).collect())
    }
    /// Faces without their holes, or as far as their surfaces go.
    pub fn surf_untrim(&self, faces: &[u64], holes_only: bool) -> Result<Vec<Solid>, Error> {
        let (b, from) = sheets::untrimmed(&self.body, faces, holes_only);
        Ok(self.pieces(b, from))
    }
    /// All that some surfaces divide it into.
    pub fn surf_pieces(&self, tools: &[Solid]) -> Result<Vec<Solid>, Error> {
        let (v, from) = sheets::pieces(&self.body, &tools.iter().map(|t| t.body.clone()).collect::<Vec<_>>());
        Ok(v.into_iter().map(|b| self.made(b, from.clone())).collect())
    }
    /// The solid each face passes through on its way.
    pub fn surf_prism(&self, by: DVec3) -> Result<Vec<Solid>, Error> {
        Ok(sheets::prism(&self.body, by).map_err(Error::Extrude)?.into_iter().map(Solid::from).collect())
    }
    /// Curves carried along a direction, both ways, onto some faces.
    pub fn project_edges<'a>(&self, edges: impl IntoIterator<Item = &'a Edge>, faces: &[u64], dir: DVec3) -> Result<Vec<Edge>, Error> {
        let curves: Vec<Piece> = edges.into_iter().map(Edge::piece).collect();
        let faces: Vec<F> = self.body.faces.iter().filter(|f| faces.contains(&f.id)).cloned().collect();
        Ok(sheets::projected(&curves, &faces, dir).map_err(Error::Validation)?.into_iter().map(|e| Edge { e }).collect())
    }
}
