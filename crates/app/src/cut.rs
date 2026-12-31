//! The model cut by a plane, to be looked at (Section View): its triangles, not
//! its solids, so that it follows the mouse. What bounds the cut is filled in
//! and hatched from the lines the triangles leave on the plane.

use std::collections::{BTreeMap, HashMap};

use bevy::math::{DVec2, DVec3, Vec3};
use mendy_document::Frame;
use mendy_kernel::{BuildOutput, EdgeInfo, RenderMesh};

/// What lies on one side of the plane.
#[derive(Default)]
pub struct Half {
    /// Each triangle with its face of the model; those that fill the cut have
    /// the number of faces and that of their body, added.
    pub mesh: RenderMesh,
    pub edges: Vec<EdgeInfo>,
}

#[derive(Default)]
pub struct Halves {
    pub kept: Half,
    /// What the plane takes off, open where it was cut.
    pub rest: Half,
    /// The hatching, each line with the number of its body.
    pub hatch: Vec<(usize, [Vec3; 2])>,
}

type Line = [DVec2; 2];

/// One side being put together: the vertices of the model it has by now.
struct Side {
    half: Half,
    at: Vec<u32>,
    new: HashMap<(u32, u32), u32>,
}

impl Side {
    fn of(m: &RenderMesh) -> Side {
        Side { half: Half::default(), at: vec![u32::MAX; m.positions.len()], new: HashMap::new() }
    }
    fn put(&mut self, p: [f32; 3], n: [f32; 3]) -> u32 {
        self.half.mesh.positions.push(p);
        self.half.mesh.normals.push(n);
        self.half.mesh.positions.len() as u32 - 1
    }
    fn vertex(&mut self, m: &RenderMesh, i: u32) -> u32 {
        if self.at[i as usize] == u32::MAX {
            self.at[i as usize] = self.put(m.positions[i as usize], m.normals[i as usize]);
        }
        self.at[i as usize]
    }
    fn tri(&mut self, t: [u32; 3], face: usize) {
        self.half.mesh.indices.extend(t);
        self.half.mesh.tri_face.push(face);
    }
}

fn point(m: &RenderMesh, i: u32) -> DVec3 {
    Vec3::from(m.positions[i as usize]).as_dvec3()
}

/// The model on both sides of a plane: kept is what lies against its normal.
/// Hatched with lines `step` apart, if it is to be.
pub fn halves(out: &BuildOutput, f: &Frame, hidden: &[bool], step: Option<f64>) -> Halves {
    let m = &out.mesh;
    let (o, x, y) = (f.origin, f.x.normalize(), f.y.normalize());
    let n = x.cross(y);
    let size = out.bbox.map_or(1.0, |(lo, hi)| hi.distance(lo));
    // As near as this it is on the plane.
    let on = (size * 2e-6).max(1e-6);
    let off = |p: DVec3| { let d = n.dot(p - o); if d.abs() <= on { 0.0 } else { d } };
    let flat = |p: DVec3| DVec2::new(x.dot(p - o), y.dot(p - o));
    let far: Vec<f64> = m.positions.iter().map(|p| off(Vec3::from(*p).as_dvec3())).collect();
    let (mut kept, mut rest) = (Side::of(m), Side::of(m));
    // Of each body: the outline of the cut, and what is drawn of it.
    let mut rims: BTreeMap<usize, Vec<Line>> = BTreeMap::new();
    let mut drawn: BTreeMap<usize, Vec<[DVec3; 2]>> = BTreeMap::new();
    let shown = |b: usize| !hidden.get(b).copied().unwrap_or(false);
    for (t, face) in m.indices.chunks_exact(3).zip(&m.tri_face) {
        let body = out.faces.get(*face).map_or(0, |f| f.solid);
        if !shown(body) {
            continue;
        }
        let t = [t[0], t[1], t[2]];
        let d = t.map(|i| far[i as usize]);
        let (below, above) = (d.iter().any(|d| *d < 0.0), d.iter().any(|d| *d > 0.0));
        if below && above {
            // Cut in two: the corner that is alone on its side, or on neither.
            let mut on_it: Vec<DVec3> = vec![];
            for (s, sign) in [(&mut kept, -1.0), (&mut rest, 1.0)] {
                let mut poly: Vec<u32> = vec![];
                on_it.clear();
                for k in 0..3 {
                    let (i, j) = (k, (k + 1) % 3);
                    if d[i] * sign >= 0.0 {
                        poly.push(s.vertex(m, t[i]));
                        if d[i] == 0.0 {
                            on_it.push(point(m, t[i]));
                        }
                    }
                    if d[i] * d[j] < 0.0 {
                        // (From below to above always: the triangle across the
                        // edge comes to the same place, to the last digit.)
                        let (a, b) = if d[i] < 0.0 { (i, j) } else { (j, i) };
                        let w = d[a] / (d[a] - d[b]);
                        let p = point(m, t[a]).lerp(point(m, t[b]), w);
                        on_it.push(p);
                        let v = match s.new.get(&(t[a], t[b])) {
                            Some(v) => *v,
                            None => {
                                let nm = |i: usize| Vec3::from(m.normals[t[i] as usize]);
                                let v = s.put(p.as_vec3().to_array(), nm(a).lerp(nm(b), w as f32).normalize_or_zero().to_array());
                                s.new.insert((t[a], t[b]), v);
                                v
                            }
                        };
                        poly.push(v);
                    }
                }
                for k in 1..poly.len().max(2) - 1 {
                    s.tri([poly[0], poly[k], poly[k + 1]], *face);
                }
            }
            if let [a, b] = on_it[..] {
                rims.entry(body).or_default().push([flat(a), flat(b)]);
                drawn.entry(body).or_default().push([a, b]);
            }
            continue;
        }
        // A face that lies on the plane belongs to the body under it.
        let p = t.map(|i| point(m, i));
        let up = !below && !above && (p[1] - p[0]).cross(p[2] - p[0]).dot(n) > 0.0;
        let s = if below || up { &mut kept } else { &mut rest };
        let v = t.map(|i| s.vertex(m, i));
        s.tri(v, *face);
        // What only comes up to the plane bounds the cut as well; but not where
        // a face lies on it, which is there already.
        if below || up {
            for k in 0..3 {
                let j = (k + 1) % 3;
                if d[k] == 0.0 && d[j] == 0.0 {
                    rims.entry(body).or_default().push([flat(p[k]), flat(p[j])]);
                }
            }
        }
    }
    // The faces of the cut, but of sheets, which have none.
    rims.retain(|b, _| !out.bodies.get(*b).is_some_and(|b| b.surface));
    let normal = n.as_vec3().to_array();
    for (body, rim) in &rims {
        for t in filled(rim, size * 1e-6) {
            let v = t.map(|q| kept.put((o + x * q.x + y * q.y).as_vec3().to_array(), normal));
            kept.tri(v, out.faces.len() + body);
        }
    }
    // The edges of the model, and of the cut. (One that lies on the plane goes
    // with what there is of its body.)
    let left: std::collections::HashSet<usize> = kept.half.mesh.tri_face.iter().map(|f| out.faces.get(*f).map_or(f.saturating_sub(out.faces.len()), |f| f.solid)).collect();
    for e in out.edges.iter().filter(|e| e.solid != usize::MAX && shown(e.solid)) {
        if e.points.iter().all(|p| off(*p) == 0.0) {
            let s = if left.contains(&e.solid) { &mut kept } else { &mut rest };
            s.half.edges.push(EdgeInfo { points: e.points.clone(), fine: vec![], long: 0.0, solid: e.solid, index: usize::MAX });
            continue;
        }
        for (s, sign) in [(&mut kept, -1.0), (&mut rest, 1.0)] {
            for points in sides(&e.points, sign, &off) {
                s.half.edges.push(EdgeInfo { points, fine: vec![], long: 0.0, solid: e.solid, index: usize::MAX });
            }
        }
    }
    for (solid, lines) in drawn {
        kept.half.edges.extend(joined(lines, size * 1e-6).into_iter().map(|points| EdgeInfo { points, fine: vec![], long: 0.0, solid, index: usize::MAX }));
    }
    let hatch = step.map_or(vec![], |s| rims.iter().flat_map(|(b, rim)| hatched(*b, rim, s)).map(|(b, l)| (b, l.map(|q| (o + x * q.x + y * q.y).as_vec3()))).collect());
    Halves { kept: kept.half, rest: rest.half, hatch }
}

/// The parts of a line on one side of the plane.
fn sides(p: &[DVec3], sign: f64, off: &dyn Fn(DVec3) -> f64) -> Vec<Vec<DVec3>> {
    let (mut all, mut run): (Vec<Vec<DVec3>>, Vec<DVec3>) = (vec![], vec![]);
    let mut out = |run: &mut Vec<DVec3>| {
        // (Not one that only touches it.)
        if run.len() > 1 && run.iter().any(|p| off(*p) != 0.0) {
            all.push(std::mem::take(run));
        }
        run.clear();
    };
    for (i, q) in p.iter().enumerate() {
        let d = off(*q) * sign;
        if i > 0 {
            let e = off(p[i - 1]) * sign;
            if d * e < 0.0 {
                run.push(p[i - 1].lerp(*q, e / (e - d)));
                if d < 0.0 {
                    out(&mut run);
                }
            }
        }
        if d >= 0.0 {
            run.push(*q);
        }
        if d < 0.0 && !run.is_empty() {
            out(&mut run);
        }
    }
    out(&mut run);
    all
}

/// Lines that follow one another, as one.
fn joined(lines: Vec<[DVec3; 2]>, near: f64) -> Vec<Vec<DVec3>> {
    let near = near.max(1e-7);
    let key = |p: DVec3| (p / near).round().as_i64vec3();
    let mut ends: HashMap<_, Vec<usize>> = HashMap::new();
    let lines: Vec<[DVec3; 2]> = lines.into_iter().filter(|l| key(l[0]) != key(l[1])).collect();
    for (i, l) in lines.iter().enumerate() {
        l.iter().for_each(|p| ends.entry(key(*p)).or_default().push(i));
    }
    let mut used = vec![false; lines.len()];
    let mut out = vec![];
    for i in 0..lines.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut run = std::collections::VecDeque::from(lines[i]);
        for back in [true, false] {
            loop {
                let end = if back { run[run.len() - 1] } else { run[0] };
                let Some(j) = ends[&key(end)].iter().copied().find(|j| !used[*j]) else { break };
                used[j] = true;
                let next = if key(lines[j][0]) == key(end) { lines[j][1] } else { lines[j][0] };
                if back { run.push_back(next) } else { run.push_front(next) }
            }
        }
        out.push(run.into());
    }
    out
}

/// Triangles that fill what these lines bound: within an odd number of them.
/// Strip by strip, from each height at which one begins or ends to the next.
/// (The strips lie over each other by next to nothing, so that nothing is
/// seen between them.)
fn filled(lines: &[Line], over: f64) -> Vec<[DVec2; 3]> {
    let mut lines: Vec<Line> = lines.iter().map(|[a, b]| if a.y <= b.y { [*a, *b] } else { [*b, *a] }).filter(|[a, b]| b.y > a.y).collect();
    lines.sort_by(|a, b| a[0].y.total_cmp(&b[0].y));
    let mut ys: Vec<f64> = lines.iter().flatten().map(|p| p.y).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|b, a| *b - *a <= over * 0.01);
    let x = |l: &Line, y: f64| l[0].x + (l[1].x - l[0].x) * (y - l[0].y) / (l[1].y - l[0].y);
    let (mut out, mut next, mut there): (Vec<[DVec2; 3]>, usize, Vec<Line>) = (vec![], 0, vec![]);
    for w in ys.windows(2) {
        let mid = 0.5 * (w[0] + w[1]);
        while next < lines.len() && lines[next][0].y < mid {
            there.push(lines[next]);
            next += 1;
        }
        there.retain(|l| l[1].y > mid);
        there.sort_by(|a, b| x(a, mid).total_cmp(&x(b, mid)));
        let (lo, hi) = (w[0] - over, w[1] + over);
        for pair in there.chunks_exact(2) {
            let [a, b] = [&pair[0], &pair[1]].map(|l| {
                // (No steeper than it is: a flat one would run off sideways.)
                let k = |y: f64| x(l, y).clamp(l[0].x.min(l[1].x), l[0].x.max(l[1].x));
                [DVec2::new(k(lo), lo), DVec2::new(k(hi), hi)]
            });
            if x(&pair[1], mid) - x(&pair[0], mid) <= over * 0.01 {
                continue;
            }
            out.push([a[0], b[0], b[1]]);
            out.push([a[0], b[1], a[1]]);
        }
    }
    out
}

/// Lines `step` apart over what an outline holds. Bodies beside each other lean
/// the other way, and those after them lie closer.
fn hatched(body: usize, rim: &[Line], step: f64) -> Vec<(usize, Line)> {
    const LEAN: [f64; 4] = [45.0, 135.0, 30.0, 150.0];
    let (s, c) = LEAN[body % 4].to_radians().sin_cos();
    let (along, over) = (DVec2::new(c, s), DVec2::new(-s, c));
    let step = step * if body % 4 > 1 { 0.7 } else { 1.0 };
    let mut at: BTreeMap<i64, Vec<f64>> = BTreeMap::new();
    for l in rim {
        let [a, b] = l.map(|p| (p.dot(along), p.dot(over)));
        for k in (a.1.min(b.1) / step).floor() as i64..=(a.1.max(b.1) / step).ceil() as i64 {
            let v = k as f64 * step;
            if (a.1 < v) != (b.1 < v) {
                at.entry(k).or_default().push(a.0 + (b.0 - a.0) * (v - a.1) / (b.1 - a.1));
            }
        }
    }
    let mut out = vec![];
    for (k, mut v) in at {
        v.sort_by(f64::total_cmp);
        out.extend(v.chunks_exact(2).filter(|p| p[1] - p[0] > step * 1e-3).map(|p| (body, [p[0], p[1]].map(|u| along * u + over * (k as f64 * step)))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::*;
    use mendy_kernel::Kernel;

    fn area(t: &[[DVec2; 3]]) -> f64 {
        t.iter().map(|t| (t[1] - t[0]).perp_dot(t[2] - t[0]) * 0.5).sum()
    }
    fn ring(c: DVec2, r: f64, n: usize) -> Vec<Line> {
        let p = |i: usize| c + DVec2::from_angle(i as f64 / n as f64 * std::f64::consts::TAU) * r;
        (0..n).map(|i| [p(i), p(i + 1)]).collect()
    }

    #[test]
    fn fills_outlines_with_holes() {
        let mut l = ring(DVec2::new(3.0, -2.0), 10.0, 90);
        let full = area(&filled(&l, 0.0));
        assert!((full - 45.0 * 100.0 * (std::f64::consts::TAU / 90.0).sin()).abs() < 1e-9);
        let hole = ring(DVec2::new(4.0, 0.0), 3.0, 33);
        l.extend(&hole);
        assert!((area(&filled(&l, 0.0)) - full + area(&filled(&hole, 0.0))).abs() < 1e-9);
        // Every line there twice: nothing.
        assert!(area(&filled(&[l.clone(), l].concat(), 0.0)).abs() < 1e-9);
    }

    /// Hatching goes as far as the outline does, and bodies beside each other
    /// lean the other way.
    #[test]
    fn hatched_as_far_as_the_outline() {
        let p = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)].map(|(x, y)| DVec2::new(x, y));
        let square: Vec<Line> = (0..4).map(|i| [p[i], p[(i + 1) % 4]]).collect();
        let one = hatched(0, &square, 1.0);
        // Across a square of 10 there is room for 14 lines at 45 degrees.
        assert!((14..=15).contains(&one.len()), "{}", one.len());
        for (_, [a, b]) in &one {
            assert!(((b.x - a.x) - (b.y - a.y)).abs() < 1e-9 && [a, b].iter().all(|p| p.min_element() > -1e-9 && p.max_element() < 10.0 + 1e-9));
        }
        assert!(hatched(1, &square, 1.0).iter().all(|(_, [a, b])| ((b.x - a.x) + (b.y - a.y)).abs() < 1e-9));
    }

    fn part(circles: &[(f64, f64)], squares: &[f64]) -> Document {
        let mut d = Document::new("x");
        let mut boss = |s| {
            let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
            d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 10.0, merge: false, ..Default::default() } });
        };
        for (r, hole) in circles {
            let mut s = sketch::Sketch::new();
            for radius in [*r, *hole] {
                let center = s.add_point(DVec2::ZERO);
                s.add_entity(sketch::EntityKind::Circle { center, radius }, false);
            }
            boss(s);
        }
        for x in squares {
            let mut s = sketch::Sketch::new();
            let p: Vec<_> = [(*x, 0.0), (x + 10.0, 0.0), (x + 10.0, 10.0), (*x, 10.0)].iter().map(|&(x, y)| s.add_point(DVec2::new(x, y))).collect();
            (0..4).for_each(|i| { s.add_line(p[i], p[(i + 1) % 4], false); });
            boss(s);
        }
        d
    }
    /// The volume and the area of a closed mesh, or of one open on a plane
    /// through the origin of `o`.
    fn volume(m: &RenderMesh, o: DVec3) -> f64 {
        m.indices.chunks_exact(3).map(|t| { let p = [0, 1, 2].map(|k| point(m, t[k]) - o); p[0].dot(p[1].cross(p[2])) / 6.0 }).sum()
    }

    /// As the kernel cuts it: both halves of a pipe, along its axis, across it
    /// and at a slant; and the faces of the cut close them.
    #[test]
    fn the_same_as_the_solids_cut() {
        let mut k = Kernel::new();
        let out = k.rebuild(&part(&[(20.0, 12.0)], &[]), None);
        let whole = volume(&out.mesh, DVec3::ZERO);
        for f in [
            StdPlane::Right.frame(),
            Frame { origin: DVec3::X * 15.0, ..StdPlane::Right.frame() },
            Frame { origin: DVec3::Z * 4.0, ..StdPlane::Front.frame() },
            Frame { origin: DVec3::new(1.0, 2.0, 5.0), x: DVec3::new(0.6, 0.0, 0.8), y: DVec3::Y },
        ] {
            let h = halves(&out, &f, &[], Some(1.0));
            let (a, b) = (volume(&h.kept.mesh, f.origin), volume(&h.rest.mesh, f.origin));
            assert!((a + b - whole).abs() < 1e-3 * whole, "{a} and {b}, not {whole}");
            let exact = k.section(&f, &[]).unwrap();
            let want = volume(&exact.mesh, f.origin);
            assert!((a - want).abs() < 2e-3 * whole, "{a}, not {want}");
            let cap = |m: &RenderMesh, on: &dyn Fn(usize) -> bool| m.indices.chunks_exact(3).zip(&m.tri_face).filter(|t| on(*t.1)).map(|(t, _)| { let p = [0, 1, 2].map(|k| point(m, t[k])); (p[1] - p[0]).cross(p[2] - p[0]).dot(f.normal()) * 0.5 }).sum::<f64>();
            let (mine, theirs) = (cap(&h.kept.mesh, &|t| t >= out.faces.len()), cap(&exact.mesh, &|t| { let g = &exact.faces[t]; g.planar && g.normal.dot(f.normal()) > 0.9999 && (g.center - f.origin).dot(f.normal()).abs() < 1e-6 }));
            assert!(mine > 1.0 && (mine - theirs).abs() < 0.02 * theirs, "{mine}, not {theirs}");
            assert!(!h.hatch.is_empty() && h.kept.edges.iter().flat_map(|e| &e.points).all(|p| (*p - f.origin).dot(f.normal()) < 1e-3));
        }
    }

    /// A plane that only touches a body fills nothing; what lies on it is of
    /// the body under it. And hidden bodies are not there.
    #[test]
    fn a_plane_on_a_face() {
        let out = Kernel::new().rebuild(&part(&[], &[0.0, 20.0]), None);
        let whole = out.mesh.tri_face.len();
        for (z, turned, kept, rest) in [(0.0, false, 0, whole), (10.0, false, whole, 0), (0.0, true, whole, 0), (10.0, true, 0, whole)] {
            let f = StdPlane::Front.frame();
            let f = Frame { origin: DVec3::Z * z, y: if turned { -f.y } else { f.y }, ..f };
            let h = halves(&out, &f, &[], Some(1.0));
            assert_eq!((h.kept.mesh.tri_face.len(), h.rest.mesh.tri_face.len(), h.hatch.len()), (kept, rest, 0), "at {z} {turned}");
            assert_eq!([&h.kept, &h.rest].map(|s| s.edges.len()), [kept, rest].map(|n| if n > 0 { out.edges.len() } else { 0 }));
        }
        let f = Frame { origin: DVec3::Z * 5.0, ..StdPlane::Front.frame() };
        let h = halves(&out, &f, &[true, false], None);
        assert!(h.kept.mesh.tri_face.iter().all(|t| if *t < out.faces.len() { out.faces[*t].solid == 1 } else { *t == out.faces.len() + 1 }));
        // The outline of the cut is one line round.
        let rim: Vec<_> = h.kept.edges.iter().filter(|e| e.points.iter().all(|p| (p.z - 5.0).abs() < 1e-6)).collect();
        assert!(rim.len() == 1 && rim[0].points[0].distance(*rim[0].points.last().unwrap()) < 1e-5);
    }

    /// How long a step of the drag takes, for the parts named in MENDY_LOOK
    /// (between semicolons); and the kernel, for what the solids take.
    #[test]
    #[ignore]
    fn how_long_it_takes() {
        for path in std::env::var("MENDY_LOOK").unwrap_or_default().split(';').filter(|p| !p.is_empty()) {
            let doc = Document::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
            let mut k = Kernel::new();
            let out = k.rebuild(&doc, None);
            let (lo, hi) = out.bbox.unwrap();
            let at = |i: usize| Frame { origin: lo.lerp(hi, (i as f64 + 0.5) / 20.0), ..StdPlane::Right.frame() };
            let mut all: Vec<f64> = (0..20).map(|i| { let t = std::time::Instant::now(); let h = halves(&out, &at(i), &[], Some(hi.distance(lo) / 70.0)); assert!(h.kept.mesh.tri_face.len() + h.rest.mesh.tri_face.len() >= out.mesh.tri_face.len()); t.elapsed().as_secs_f64() * 1e3 }).collect();
            all.sort_by(f64::total_cmp);
            let t = std::time::Instant::now();
            let _ = k.section(&at(9), &[]);
            println!("{}: {} triangles, {:.1} ms, at most {:.1}; the solids {:.0} ms for one half", path.rsplit('/').next().unwrap(), out.mesh.tri_face.len(), all[10], all[19], t.elapsed().as_secs_f64() * 1e3);
        }
    }
}
