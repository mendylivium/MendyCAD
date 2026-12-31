//! Sweeps: a profile, or a circle, along a path; turned as it goes (twist),
//! or turning and growing to stay on guide curves.

use super::*;
use mendy_document::profile::Loop;

/// A closed line of the profile, and the holes in it, in space.
type Ring = (Vec<Edge>, Vec<Vec<Edge>>);

pub(crate) fn build(doc: &Document, state: &State, prof: FeatureId, path: FeatureId, more: &SweepMore) -> Result<Vec<Solid>, String> {
    // The profile, and where it is nearest the path.
    let sketch = match more.circle {
        Some(_) => None,
        None => {
            let (s, frame) = get_sketch(doc, state, prof)?;
            let mut regions = profile::regions(s);
            if let Some(t) = &more.thin {
                regions = thin_regions(s, regions, t)?;
            }
            let first = regions.first().ok_or("The profile sketch has no closed contours.")?;
            let near = frame.to_world(first.outer[0].start());
            Some((regions, frame, near))
        }
    };
    let (spine, up) = sweep_path(doc, state, path, sketch.as_ref().map_or(DVec3::ZERO, |s| s.2))?;
    let line = polyline_of(&spine);
    let (regions, frame) = match (sketch, more.circle) {
        (Some((r, f, _)), _) => (r, f),
        (None, Some(diameter)) => {
            if diameter <= 0.0 {
                return Err("The diameter must be greater than zero.".into());
            }
            let t = (line[1] - line[0]).normalize_or(DVec3::Z);
            let x = t.any_orthonormal_vector();
            let ring = |r: f64| vec![Seg::Circle { center: DVec2::ZERO, radius: r }];
            let r = diameter / 2.0;
            let region = match &more.thin {
                None => Region { outer: ring(r), holes: vec![] },
                Some(w) => {
                    let (inner, outer) = if w.mid_plane { (r - w.thickness / 2.0, r + w.thickness / 2.0) } else if w.reverse { (r, r + w.thickness) } else { (r - w.thickness, r) };
                    if inner <= 1e-6 {
                        return Err("The wall is thicker than the circle.".into());
                    }
                    Region { outer: ring(outer), holes: vec![ring(inner)] }
                }
            };
            (vec![region], Frame { origin: line[0], x, y: t.cross(x) })
        }
        _ => return Err("Select a profile sketch, or use Circular Profile.".into()),
    };
    // (A twist as well: the profile carried along a line that winds round the
    // path loses some of itself, 2% of a square turned once in 16 times its
    // width.)
    if !more.guides.is_empty() || more.twist_deg.abs() > 1e-9 {
        let guides = more.guides.iter().map(|g| Ok(polyline_of(&sweep_path(doc, state, *g, regions_start(&regions, &frame))?.0))).collect::<Result<Vec<_>, String>>()?;
        return guided(&regions, &frame, &line, &guides, more.twist_deg);
    }
    let one = |edges: &[Edge]| -> Result<Solid, String> {
        let orient = match more.keep_normal {
            true => ProfileOrient::Fixed,
            false if up.length() < 1e-9 => ProfileOrient::Torsion,
            false => ProfileOrient::Up(k(up)),
        };
        Solid::sweep(edges, &spine, orient).map_err(|e| format!("The profile could not be swept along the path: {e:?}"))
    };
    let mut tool = vec![];
    for r in &regions {
        let (outer, holes) = ring(r, &frame)?;
        tool.extend(hollowed(one(&outer)?, holes.iter().map(|h| one(h)).collect::<Result<_, _>>()?)?);
    }
    one_tool(tool, &regions)
}

fn regions_start(regions: &[Region], frame: &Frame) -> DVec3 {
    regions.first().map_or(DVec3::ZERO, |r| frame.to_world(r.outer[0].start()))
}

fn ring(r: &Region, frame: &Frame) -> Result<Ring, String> {
    let of = |l: &Loop| l.iter().map(|s| seg_edges(s, frame, DVec3::ZERO)).collect::<Result<Vec<_>, _>>();
    Ok((of(&r.outer)?, r.holes.iter().map(of).collect::<Result<_, _>>()?))
}

fn hollowed(outer: Solid, holes: Vec<Solid>) -> Result<Vec<Solid>, String> {
    let mut b = Boolean::<Solid>::from(&outer);
    for h in &holes {
        b = b - Boolean::<Solid>::from(h);
    }
    bodies_of(b)
}

/// Points along edges that follow one another.
fn polyline_of(edges: &[Edge]) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = vec![];
    for e in edges {
        let mut pts: Vec<DVec3> = e.approximation_segments(Tessellation { deflection_linear: 0.01, deflection_angular: 0.05, relative_linear: false }).into_iter().map(d).collect();
        if let Some(l) = out.last() {
            if pts.last().is_some_and(|q| q.distance(*l) < pts[0].distance(*l)) {
                pts.reverse();
            }
            pts.retain(|p| p.distance(*l) > 1e-9);
        }
        out.extend(pts);
    }
    out
}

/// A place along the path: the point, and two directions across it that turn
/// as little as they can from one place to the next.
#[derive(Clone, Copy)]
struct Place {
    at: DVec3,
    x: DVec3,
    y: DVec3,
    /// How far along the path, from 0 to 1.
    far: f64,
}

/// `n` places evenly along the path, the first with `x` across it.
fn places(line: &[DVec3], n: usize, x: DVec3) -> Vec<Place> {
    let mut len = vec![0.0];
    for w in line.windows(2) {
        len.push(len[len.len() - 1] + w[0].distance(w[1]));
    }
    let total = len[len.len() - 1];
    let mut t = (line[1] - line[0]).normalize_or(DVec3::Z);
    let mut x = (x - t * x.dot(t)).try_normalize().unwrap_or_else(|| t.any_orthonormal_vector());
    let mut out: Vec<Place> = vec![];
    let mut i = 0;
    for k in 0..n {
        let s = total * k as f64 / (n - 1) as f64;
        while i + 2 < line.len() && len[i + 1] < s {
            i += 1;
            // Past a bend: turned as the path turns.
            let u = (line[i + 1] - line[i]).normalize_or(t);
            x = glam::DQuat::from_rotation_arc(t, u) * x;
            t = u;
        }
        let part = (s - len[i]) / (len[i + 1] - len[i]).max(1e-12);
        // Between two pieces of the line the direction changes gradually.
        let ahead = if i + 2 < line.len() { (line[i + 2] - line[i + 1]).normalize_or(t) } else { t };
        let before = if i > 0 { (line[i] - line[i - 1]).normalize_or(t) } else { t };
        let u = if part > 0.5 { t.lerp((t + ahead) / 2.0, (part - 0.5) * 2.0) } else { t.lerp((t + before) / 2.0, (0.5 - part) * 2.0) }.normalize_or(t);
        let q = glam::DQuat::from_rotation_arc(t, u);
        let across = q * x;
        out.push(Place { at: line[i] + (line[i + 1] - line[i]) * part, x: across, y: u.cross(across), far: s / total });
    }
    out
}

/// The profile at places along the path, moved, turned and grown so that
/// where it met the guide curves it still does, and one skin through all.
fn guided(regions: &[Region], frame: &Frame, line: &[DVec3], guides: &[Vec<DVec3>], twist_deg: f64) -> Result<Vec<Solid>, String> {
    if guides.len() > 2 {
        return Err("A sweep takes one guide curve or two.".into());
    }
    // As many places as the path and the guides need to be followed.
    let bends = guides.iter().chain(std::iter::once(&line.to_vec())).map(|l| l.windows(3).map(|w| (w[1] - w[0]).normalize_or_zero().angle_between((w[2] - w[1]).normalize_or(DVec3::X)).abs()).filter(|a| a.is_finite()).sum::<f64>()).fold(0.0, f64::max);
    let turns = twist_deg.abs() / 7.5;
    if turns > 960.0 {
        return Err("A sweep twists 20 times round at the most.".into());
    }
    let n = (bends / 0.12).ceil().clamp(16.0, 90.0).max(turns.ceil()) as usize;
    // A path with corners has no one skin through all its places.
    if line.windows(3).any(|w| (w[1] - w[0]).normalize_or_zero().dot((w[2] - w[1]).normalize_or_zero()) < 0.95) {
        return Err("Guide curves and a twist need a path without sharp corners. Round them first.".into());
    }
    let all = places(line, n + 1, frame.x);
    let flat = |p: &Place, q: DVec3| DVec2::new((q - p.at).dot(p.x), (q - p.at).dot(p.y));
    let first = all[0];
    // Where the guides go through the plane at a place, near where they did
    // at the one before.
    let mut last: Vec<DVec3> = vec![];
    let mut met: Vec<Vec<DVec2>> = vec![];
    for (i, p) in all.iter().enumerate() {
        let normal = p.x.cross(p.y);
        let mut here = vec![];
        for (g, guide) in guides.iter().enumerate() {
            let near = last.get(g).copied().unwrap_or(guide[0]);
            let hit = loft::crossing(guide, p.at, normal, near).or_else(|| {
                // The guide may end a little short of the last place.
                let end = if guide[0].distance(near) < guide[guide.len() - 1].distance(near) { guide[0] } else { guide[guide.len() - 1] };
                (i + 1 == all.len() || i == 0).then_some(end)
            });
            here.push(hit.ok_or(format!("Guide curve {} does not reach along all of the path.", g + 1))?);
        }
        met.push(here.iter().map(|q| flat(p, *q)).collect());
        last = here;
    }
    // Complex numbers: to multiply by one is to turn and to grow.
    let times = |a: DVec2, b: DVec2| DVec2::new(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
    let over = |a: DVec2, b: DVec2| times(a, DVec2::new(b.x, -b.y)) / b.length_squared();
    let start = &met[0];
    if start.len() == 1 && start[0].length() < 1e-6 || start.len() == 2 && start[0].distance(start[1]) < 1e-6 {
        return Err("The guide curve must begin on the profile, away from the path.".into());
    }
    let mut tool = vec![];
    for r in regions {
        let skin = |l: &Loop| -> Result<Solid, String> {
            let mut sections: Vec<Vec<Edge>> = vec![];
            for (p, g) in all.iter().zip(&met) {
                let (turn, shift) = match (&start[..], &g[..]) {
                    ([a, b], [c, d]) => { let z = over(*d - *c, *b - *a); (z, *c - times(z, *a)) }
                    ([a], [c]) => (over(*c, *a), DVec2::ZERO),
                    ([], []) => (DVec2::X, DVec2::ZERO),
                    _ => return Err("The guide curves are lost on the way.".into()),
                };
                let turn = times(turn, DVec2::from_angle((twist_deg * p.far).to_radians()));
                if turn.length() < 1e-4 {
                    return Err("The guide curve comes onto the path: the profile would shrink to nothing.".into());
                }
                let to = |q: DVec2| times(turn, flat(&first, frame.to_world(q))) + shift;
                let moved: Loop = l.iter().map(|s| carried(s, &to, turn.length())).collect();
                let at = Frame { origin: p.at, x: p.x, y: p.y };
                sections.push(moved.iter().map(|s| seg_edges(s, &at, DVec3::ZERO)).collect::<Result<_, _>>()?);
            }
            Solid::loft(sections.iter().map(|s| s.iter()), false).map_err(|e| format!("The profile could not follow the guide curves: {e:?}"))
        };
        tool.extend(hollowed(skin(&r.outer)?, r.holes.iter().map(skin).collect::<Result<_, _>>()?)?);
    }
    one_tool(tool, regions)
}

fn carried(s: &Seg, to: &dyn Fn(DVec2) -> DVec2, grown: f64) -> Seg {
    match s {
        Seg::Line(a, b) => Seg::Line(to(*a), to(*b)),
        Seg::Arc { start, mid, end, center } => Seg::Arc { start: to(*start), mid: to(*mid), end: to(*end), center: to(*center) },
        Seg::Circle { center, radius } => Seg::Circle { center: to(*center), radius: radius * grown },
        Seg::Spline { pts, closed } => Seg::Spline { pts: pts.iter().map(|p| to(*p)).collect(), closed: *closed },
    }
}
