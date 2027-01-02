//! Connection Point: where something else connects to a part, given by a
//! round edge, a cylinder or a flat face. It is where that is when the part
//! changes, and is one of the document's ports for whatever asks for them.

use serde::{Deserialize, Serialize};

use crate::{DVec3, EdgeRef, FaceRef};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConnectKind {
    /// A pipe is welded or glued onto it.
    #[default]
    Pipe,
    /// A pipe goes into it.
    Socket,
    Thread,
    /// A flange is bolted to it.
    Flange,
    /// A saddle on a pipe.
    Saddle,
}

impl ConnectKind {
    pub const ALL: [ConnectKind; 5] = [ConnectKind::Pipe, ConnectKind::Socket, ConnectKind::Thread, ConnectKind::Flange, ConnectKind::Saddle];

    pub fn label(self) -> &'static str {
        match self {
            ConnectKind::Pipe => "Pipe End",
            ConnectKind::Socket => "Socket",
            ConnectKind::Thread => "Thread",
            ConnectKind::Flange => "Flange",
            ConnectKind::Saddle => "Saddle",
        }
    }

    /// As the plugins know it, in [`crate::plugin::Port`].
    pub fn name(self) -> &'static str {
        match self {
            ConnectKind::Pipe => "pipe",
            ConnectKind::Socket => "socket",
            ConnectKind::Thread => "thread",
            ConnectKind::Flange => "flange",
            ConnectKind::Saddle => "saddle",
        }
    }

    /// Does what connects go into it?
    pub fn deep(self) -> bool {
        matches!(self, ConnectKind::Socket | ConnectKind::Thread)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum ConnectAt {
    Edge(EdgeRef),
    Face(FaceRef),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Connect {
    pub at: Option<ConnectAt>,
    #[serde(default)]
    pub kind: ConnectKind,
    /// As "DN50" or "d63".
    #[serde(default)]
    pub size: String,
    /// How far what connects goes in. Of a flange: how thick it is, 0 for as
    /// thick as they are in this size.
    #[serde(default)]
    pub depth: f64,
    #[serde(default)]
    pub flip: bool,
    /// The same on the other side, as of a valve.
    #[serde(default)]
    pub both: bool,
}

/// A round edge, or a part of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub center: DVec3,
    pub axis: DVec3,
    pub radius: f64,
}

/// The circle these points of an edge are on.
pub fn ring(p: &[DVec3]) -> Option<Ring> {
    if p.len() < 4 {
        return None;
    }
    let (a, b, c) = (p[0], p[p.len() / 3], p[2 * p.len() / 3]);
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    if n.length() < 1e-9 * (ab.length_squared() + ac.length_squared()) || n.length_squared() == 0.0 {
        return None;
    }
    let center = a + (n.cross(ab) * ac.length_squared() + ac.cross(n) * ab.length_squared()) / (2.0 * n.length_squared());
    let (axis, radius) = (n.normalize(), a.distance(center));
    let on = |q: &DVec3| (q.distance(center) - radius).abs() < 1e-3 * radius && (*q - center).dot(axis).abs() < 1e-3 * radius;
    p.iter().all(on).then_some(Ring { center, axis, radius })
}

/// What was clicked.
#[derive(Clone, Copy, Debug)]
pub enum Pick {
    Ring(Ring),
    /// The middle of a flat face, and the way out of it.
    Flat(DVec3, DVec3),
    /// A cylinder: a point of its axis beside the middle of the face.
    Round { middle: DVec3, axis: DVec3, radius: f64 },
}

/// Where it is, and the way out of the part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub at: DVec3,
    pub out: DVec3,
    /// Of the round edge there; 0 if there is none.
    pub radius: f64,
    /// How long the cylinder behind it is.
    pub length: Option<f64>,
}

/// The ring is round this axis.
fn on_axis(r: &Ring, at: DVec3, axis: DVec3) -> bool {
    r.axis.cross(axis).length() < 1e-3 && (r.center - at).cross(axis).length() < 1e-3 * r.radius.max(1.0)
}

fn alike(a: f64, b: f64) -> bool {
    (a - b).abs() < 2e-3 * a.max(b)
}

/// Where a connection point is, and the one on the other side if `both`.
/// `rings` are the round edges of the part, `corners` those of a box round it.
pub fn place(pick: Pick, rings: &[Ring], corners: (DVec3, DVec3), flip: bool, both: bool) -> Result<Vec<Place>, String> {
    // How far the part goes on from a point: it is less where it is open.
    let beyond = |p: DVec3, d: DVec3| {
        let far = |i: usize| if d[i] > 0.0 { corners.1[i] } else { corners.0[i] };
        (0..3).map(|i| (far(i) - p[i]) * d[i]).sum::<f64>()
    };
    // The next edge like it on the same axis, going this way.
    let next = |at: DVec3, way: DVec3, radius: f64| {
        let along = rings.iter().filter(|r| on_axis(r, at, way) && alike(r.radius, radius)).map(|r| (r.center - at).dot(way));
        along.filter(|t| *t > 1e-3).min_by(f64::total_cmp)
    };
    let first = match pick {
        Pick::Ring(r) => {
            let out = if (beyond(r.center, r.axis) > beyond(r.center, -r.axis) + 1e-6) != flip { -r.axis } else { r.axis };
            Place { at: r.center, out, radius: r.radius, length: next(r.center, -out, r.radius) }
        }
        Pick::Flat(middle, normal) => {
            // Round faces may have a slot or a key: the rim has the middle.
            // (Where there is a hole in the middle, what is given as the
            // middle is a point of its edge.)
            let rim = rings.iter().filter(|r| r.axis.cross(normal).length() < 1e-3 && (r.center - middle).dot(normal).abs() < 1e-3 && r.center.distance(middle) < 1.001 * r.radius);
            let rim = rim.max_by(|a, b| a.radius.total_cmp(&b.radius));
            let at = rim.map_or(middle, |r| r.center);
            Place { at, out: if flip { -normal } else { normal }, radius: rim.map_or(0.0, |r| r.radius), length: None }
        }
        Pick::Round { middle, axis, radius } => {
            let (up, down) = next(middle, axis, radius).zip(next(middle, -axis, radius)).ok_or("The ends of this face are not round. Click a round edge instead.")?;
            let ends = [(middle + axis * up, axis), (middle - axis * down, -axis)];
            let second = beyond(ends[0].0, ends[0].1) > beyond(ends[1].0, ends[1].1) + 1e-6;
            let (at, out) = ends[usize::from(second != flip)];
            Place { at, out, radius, length: Some(up + down) }
        }
    };
    let mut all = vec![first];
    if both {
        let Place { at, out, radius, length } = first;
        let back = rings.iter().filter(|r| radius > 0.0 && on_axis(r, at, out) && alike(r.radius, radius)).map(|r| (at - r.center).dot(out));
        // (Not the inner end of its own socket.)
        let far = back.filter(|t| *t > length.unwrap_or(0.0) + 1e-3).max_by(f64::total_cmp);
        let far = far.or(length.filter(|_| matches!(pick, Pick::Ring(_)))).ok_or("There is no round edge like this one on the other side.")?;
        all.push(Place { at: at - out * far, out: -out, radius, length });
    }
    Ok(all)
}

/// The bolt holes round it: across their middles, and how many.
pub fn bolt_circle(p: &Place, rings: &[Ring]) -> Option<(f64, usize)> {
    let near = |r: &&Ring| {
        let d = r.center - p.at;
        let (along, off) = (d.dot(p.out), d.cross(p.out).length());
        r.axis.cross(p.out).length() < 1e-3 && along.abs() < 8.0 && off > 3.0 * r.radius
    };
    let mut groups: Vec<(f64, f64, Vec<DVec3>)> = vec![];
    for r in rings.iter().filter(near) {
        let (off, at) = ((r.center - p.at).cross(p.out).length(), r.center - p.out * (r.center - p.at).dot(p.out));
        match groups.iter_mut().find(|g| alike(g.0, off) && alike(g.1, r.radius)) {
            Some(g) if g.2.iter().any(|q| q.distance(at) < 1e-2) => {}
            Some(g) => g.2.push(at),
            None => groups.push((off, r.radius, vec![at])),
        }
    }
    let best = groups.into_iter().filter(|g| g.2.len() >= 3 && g.2.len() % 2 == 0).max_by_key(|g| g.2.len())?;
    Some((2.0 * best.0, best.2.len()))
}

/// Nominal size, its pipes outside by EN 10220 and ASME B36.10, and the
/// bolt circles with their holes of PN16 (EN 1092-1) and Class 150 (B16.5).
type Steel = (&'static str, &'static str, f64, f64, (f64, usize), (f64, usize));
const STEEL: [Steel; 14] = [
    ("DN10", "NPS 3/8", 17.2, 17.1, (60.0, 4), (0.0, 0)),
    ("DN15", "NPS 1/2", 21.3, 21.3, (65.0, 4), (60.3, 4)),
    ("DN20", "NPS 3/4", 26.9, 26.7, (75.0, 4), (69.9, 4)),
    ("DN25", "NPS 1", 33.7, 33.4, (85.0, 4), (79.4, 4)),
    ("DN32", "NPS 1 1/4", 42.4, 42.2, (100.0, 4), (88.9, 4)),
    ("DN40", "NPS 1 1/2", 48.3, 48.3, (110.0, 4), (98.4, 4)),
    ("DN50", "NPS 2", 60.3, 60.3, (125.0, 4), (120.7, 4)),
    ("DN65", "NPS 2 1/2", 76.1, 73.0, (145.0, 8), (139.7, 4)),
    ("DN80", "NPS 3", 88.9, 88.9, (160.0, 8), (152.4, 4)),
    ("DN100", "NPS 4", 114.3, 114.3, (180.0, 8), (190.5, 8)),
    ("DN125", "NPS 5", 139.7, 141.3, (210.0, 8), (215.9, 8)),
    ("DN150", "NPS 6", 168.3, 168.3, (240.0, 8), (241.3, 8)),
    ("DN200", "NPS 8", 219.1, 219.1, (295.0, 12), (298.5, 8)),
    ("DN250", "NPS 10", 273.0, 273.0, (355.0, 12), (362.0, 12)),
];
/// Plastic pipes are named by their outside diameter.
const PLASTIC: [u32; 17] = [16, 20, 25, 32, 40, 50, 63, 75, 90, 110, 125, 140, 160, 200, 225, 250, 315];
/// Pipe threads, ISO 228: outside and at the root.
const THREADS: [(&str, f64, f64); 12] = [
    ("G 1/8", 9.73, 8.57),
    ("G 1/4", 13.16, 11.45),
    ("G 3/8", 16.66, 14.95),
    ("G 1/2", 20.96, 18.63),
    ("G 3/4", 26.44, 24.12),
    ("G 1", 33.25, 30.29),
    ("G 1 1/4", 41.91, 38.95),
    ("G 1 1/2", 47.8, 44.85),
    ("G 2", 59.61, 56.66),
    ("G 2 1/2", 75.18, 72.23),
    ("G 3", 87.88, 84.93),
    ("G 4", 113.03, 110.07),
];

/// The sizes to choose from.
pub fn sizes(kind: ConnectKind) -> Vec<String> {
    let steel = || STEEL.iter().map(|s| s.0.to_string()).chain(STEEL.iter().map(|s| s.1.to_string()));
    let plastic = || PLASTIC.iter().map(|d| format!("d{d}"));
    match kind {
        ConnectKind::Thread => THREADS.iter().map(|t| t.0.to_string()).collect(),
        ConnectKind::Socket | ConnectKind::Saddle => plastic().chain(steel()).collect(),
        _ => steel().chain(plastic()).collect(),
    }
}

/// The size it seems to have, from how wide the round edge is and the bolts
/// round it. None: of none that is common.
pub fn propose(kind: ConnectKind, across: f64, bolts: Option<(f64, usize)>) -> Option<String> {
    let nearest = |list: Vec<(String, f64)>, off: f64| list.into_iter().map(|(n, d)| (n, (d - across).abs())).filter(|x| x.1 <= off).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
    let steel = || STEEL.iter().map(|s| (s.0.to_string(), s.2)).chain(STEEL.iter().map(|s| (s.1.to_string(), s.3)));
    let plastic = || PLASTIC.iter().map(|d| (format!("d{d}"), f64::from(*d)));
    // As wide inside as it is called.
    let inside = || nearest(STEEL.iter().filter_map(|s| Some((s.0.to_string(), s.0[2..].parse().ok()?))).collect(), 0.03 * across);
    match kind {
        ConnectKind::Flange => {
            let by_bolts = bolts.and_then(|(d, n)| {
                let fits = |c: (f64, usize)| c.1 == n && (c.0 - d).abs() < 0.9;
                STEEL.iter().find(|s| fits(s.4)).map(|s| s.0).or_else(|| STEEL.iter().find(|s| fits(s.5)).map(|s| s.1)).map(String::from)
            });
            by_bolts.or_else(|| nearest(steel().collect(), 0.5)).or_else(inside)
        }
        ConnectKind::Thread => nearest(THREADS.iter().flat_map(|t| [(t.0.to_string(), t.1), (t.0.to_string(), t.2)]).collect(), 0.6),
        // What goes in is a little smaller than the hole.
        ConnectKind::Socket => {
            let gap = |d: f64| (-0.05..=0.4 + 0.012 * d).contains(&(across - d));
            let fits = |l: Vec<(String, f64)>| l.into_iter().filter(|x| gap(x.1)).min_by(|a, b| (across - a.1).total_cmp(&(across - b.1))).map(|x| x.0);
            fits(plastic().collect()).or_else(|| fits(steel().collect()))
        }
        ConnectKind::Pipe | ConnectKind::Saddle => nearest(steel().chain(plastic()).collect(), 0.35).or_else(inside),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(z: f64, radius: f64, x: f64) -> Ring {
        let p: Vec<DVec3> = (0..=32).map(|i| f64::from(i) * std::f64::consts::TAU / 32.0).map(|a| DVec3::new(x + radius * a.cos(), radius * a.sin(), z)).collect();
        ring(&p).unwrap()
    }

    #[test]
    fn circles_and_others() {
        let c = circle(5.0, 10.0, 3.0);
        assert!(c.center.distance(DVec3::new(3.0, 0.0, 5.0)) < 1e-9 && (c.radius - 10.0).abs() < 1e-9);
        let line: Vec<DVec3> = (0..9).map(|i| DVec3::X * f64::from(i)).collect();
        assert_eq!(ring(&line), None);
        let oval: Vec<DVec3> = (0..=32).map(|i| f64::from(i) * 0.19).map(|a: f64| DVec3::new(10.0 * a.cos(), 9.0 * a.sin(), 0.0)).collect();
        assert_eq!(ring(&oval), None);
    }

    /// A valve from z = 0 to 100, with a socket 30 deep at each end.
    #[test]
    fn a_socket_at_each_end() {
        let rings = [circle(0.0, 31.6, 0.0), circle(30.0, 31.6, 0.0), circle(70.0, 31.6, 0.0), circle(100.0, 31.6, 0.0), circle(0.0, 40.0, 0.0), circle(100.0, 40.0, 0.0)];
        let corners = (DVec3::new(-40.0, -40.0, 0.0), DVec3::new(40.0, 40.0, 100.0));
        let edge = place(Pick::Ring(rings[3]), &rings, corners, false, true).unwrap();
        let top = Place { at: DVec3::Z * 100.0, out: DVec3::Z, radius: 31.6, length: Some(30.0) };
        let same = |a: &Place, b: &Place| a.at.distance(b.at) < 1e-6 && a.out.distance(b.out) < 1e-6 && (a.length.unwrap() - b.length.unwrap()).abs() < 1e-6;
        assert!(same(&edge[0], &top), "{edge:?}");
        let bottom = Place { at: DVec3::ZERO, out: -DVec3::Z, ..top };
        assert!(same(&edge[1], &bottom), "{edge:?}");
        // The same from the face of the socket, whichever way its axis goes.
        for axis in [DVec3::Z, -DVec3::Z] {
            let face = place(Pick::Round { middle: DVec3::Z * 85.0, axis, radius: 31.6 }, &rings, corners, false, true).unwrap();
            assert!(same(&face[0], &top) && same(&face[1], &bottom), "{face:?}");
        }
        let turned = place(Pick::Ring(rings[3]), &rings, corners, true, false).unwrap();
        assert_eq!((turned[0].at, turned[0].out.z), (edge[0].at, -1.0));
        // A plain tube has its two ends; a lone edge has no other side.
        let tube = [rings[4], rings[5]];
        let both = place(Pick::Ring(tube[1]), &tube, corners, false, true).unwrap();
        assert!(both[1].at.length() < 1e-6 && both[1].out.z < -0.99);
        assert!(place(Pick::Ring(tube[1]), &tube[1..], corners, false, true).is_err());
        assert!(place(Pick::Round { middle: DVec3::Z * 50.0, axis: DVec3::Z, radius: 12.0 }, &rings, corners, false, false).is_err());
    }

    #[test]
    fn sizes_are_proposed() {
        use ConnectKind::*;
        let say = |k, d, b| propose(k, d, b).unwrap_or_default();
        assert_eq!(say(Socket, 63.2, None), "d63");
        assert_eq!(say(Socket, 20.0, None), "d20");
        assert_eq!(say(Socket, 21.7, None), "DN15");
        assert_eq!(say(Flange, 54.5, Some((125.0, 4))), "DN50");
        assert_eq!(say(Flange, 102.3, Some((190.5, 8))), "NPS 4");
        assert_eq!(say(Pipe, 60.3, None), "DN50");
        assert_eq!(say(Pipe, 50.0, None), "d50");
        assert_eq!(say(Pipe, 73.0, None), "NPS 2 1/2");
        assert_eq!(say(Thread, 18.63, None), "G 1/2");
        assert_eq!(say(Pipe, 7.0, None), "");
        for k in ConnectKind::ALL {
            assert!(!sizes(k).is_empty());
        }
    }

    /// The middle of a face with a hole there is given on the edge of it.
    #[test]
    fn a_flat_face_with_a_hole() {
        let rings = [circle(5.0, 20.0, 0.0), circle(5.0, 80.0, 0.0), circle(5.0, 9.0, 60.0), circle(0.0, 90.0, 0.0)];
        let corners = (DVec3::new(-90.0, -90.0, 0.0), DVec3::new(90.0, 90.0, 5.0));
        for middle in [DVec3::Z * 5.0, DVec3::new(20.0, 0.0, 5.0)] {
            let p = place(Pick::Flat(middle, DVec3::Z), &rings, corners, false, false).unwrap()[0];
            assert!(p.at.distance(DVec3::Z * 5.0) < 1e-6 && (p.radius - 80.0).abs() < 1e-6, "{p:?}");
            // A square one: by the hole.
            let p = place(Pick::Flat(middle, DVec3::Z), &[rings[0], rings[2]], corners, false, false).unwrap()[0];
            assert!(p.at.distance(DVec3::Z * 5.0) < 1e-6 && (p.radius - 20.0).abs() < 1e-6, "{p:?}");
        }
    }

    #[test]
    fn the_bolts_of_a_flange() {
        let hole = |k: f64| {
            let a = (k + 0.5) * std::f64::consts::FRAC_PI_2;
            Ring { center: DVec3::new(62.5 * a.cos(), 62.5 * a.sin(), -2.0), axis: DVec3::Z, radius: 9.0 }
        };
        let mut rings: Vec<Ring> = (0..4).map(|k| hole(f64::from(k))).collect();
        rings.extend(rings.clone().into_iter().map(|r| Ring { center: r.center - DVec3::Z * 5.0, ..r }));
        rings.push(circle(0.0, 51.0, 0.0));
        let corners = (DVec3::new(-82.0, -82.0, -60.0), DVec3::new(82.0, 82.0, 0.0));
        let p = place(Pick::Flat(DVec3::new(2.0, 0.0, 0.0), DVec3::Z), &rings, corners, false, false).unwrap()[0];
        assert!(p.at.length() < 1e-9 && (p.radius - 51.0).abs() < 1e-9, "{p:?}");
        let (d, n) = bolt_circle(&p, &rings).unwrap();
        assert!((d - 125.0).abs() < 1e-9 && n == 4);
    }
}
