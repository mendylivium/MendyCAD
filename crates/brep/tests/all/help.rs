//! Checks and little shapes that the tests share.

use glam::DVec3;
use mendy_brep::curve::{Curve, Fine};
use mendy_brep::make::*;
use mendy_brep::math::*;
use mendy_brep::topo::*;
use std::collections::HashMap;

pub const FINE: Fine = Fine { chord: 0.002, angle: 0.15, relative: true };

/// Volume of the triangles; panics unless every side of one is shared.
pub fn mesh_volume(b: &Body, name: &str) -> f64 {
    let mut ids: HashMap<[u64; 3], usize> = HashMap::new();
    let mut sides: HashMap<(usize, usize), i32> = HashMap::new();
    let mut v = 0.0;
    for f in &b.faces {
        let t = f.tris(FINE);
        assert!(!t.t.is_empty(), "{name}: a face without triangles: {:?}", f.s);
        for k in &t.t {
            let p = k.map(|i| t.p[i as usize]);
            let n = t.n[k[0] as usize] + t.n[k[1] as usize] + t.n[k[2] as usize];
            let c = (p[1] - p[0]).cross(p[2] - p[0]);
            assert!(c.dot(n) > -1e-9, "{name}: a triangle looks the wrong way by {} {p:?} {:?}", c.dot(n), f.s);
            v += p[0].dot(p[1].cross(p[2])) / 6.0;
            let i = p.map(|p| {
                let n = ids.len();
                *ids.entry(p.to_array().map(|x| (x + 0.0).to_bits())).or_insert(n)
            });
            for j in 0..3 {
                *sides.entry((i[j], i[(j + 1) % 3])).or_default() += 1;
            }
        }
    }
    let open = sides.iter().filter(|((a, b), n)| sides.get(&(*b, *a)) != Some(n)).count();
    assert_eq!(open, 0, "{name}: the triangles do not close");
    v
}

pub fn check(name: &str, b: &Body, volume: f64, area: f64) {
    assert!(b.closed(), "{name}: not closed");
    let m = b.mass();
    assert!((m.volume - volume).abs() < 1e-7 * volume.abs().max(1.0), "{name}: volume {} for {volume}", m.volume);
    assert!((m.area - area).abs() < 1e-7 * area.max(1.0), "{name}: area {} for {area}", m.area);
    let v = mesh_volume(b, name);
    assert!((v - volume).abs() < 0.02 * volume.abs(), "{name}: triangles hold {v}, not {volume}");
}

pub fn line(a: DVec3, b: DVec3) -> Piece {
    let (c, a, b) = Curve::line(a, b).unwrap();
    Piece { c, a, b }
}

pub fn poly(p: &[[f64; 3]]) -> Vec<Piece> {
    (0..p.len()).map(|i| line(p[i].into(), p[(i + 1) % p.len()].into())).collect()
}

pub fn circle(o: DVec3, n: DVec3, r: f64) -> Piece {
    Piece { c: Curve::Circle { f: Frame::new(o, n), r }, a: 0.0, b: TAU }
}

pub fn flat(p: &[Piece]) -> F {
    let c = chains(p, 1e-6);
    assert!(c.iter().all(|c| c.1));
    let l: Vec<Loop> = c.into_iter().map(|c| c.0).collect();
    let f = plane_of(&l.iter().flatten().collect::<Vec<_>>()).unwrap();
    flat_faces(l, &f).unwrap().remove(0)
}
