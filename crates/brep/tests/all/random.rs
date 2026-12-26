//! Made-up solids, the same as those both kernels are compared by
//! (`crates/kernel-brep/stress.py`): some of them must add up here.

use mendy_brep as cadrum;
use mendy_brep::{Error, curve, topo};
include!("../stress.in");

fn pair(kind: &str, seed: u64) -> (Solid, Solid) {
    let mut d = Dice(seed * 1000 + kind.len() as u64 * 77 + kind.as_bytes()[0] as u64);
    let mut one = || match kind {
        "long" => far(&mut d),
        _ => basic(&mut d, kind == "grid"),
    };
    (one(), one())
}

/// What its triangles hold.
pub fn mesh(s: &Solid) -> f64 {
    let m = Solid::mesh([s], Default::default()).unwrap();
    let p = &m.vertices;
    m.indices.chunks_exact(3).map(|t| p[t[0] as usize].dot(p[t[1] as usize].cross(p[t[2] as usize])) / 6.0).sum()
}

#[test]
fn pairs_add_up() {
    for (kind, seeds) in [("bool", 0..40), ("grid", 0..60), ("long", 0..80)] {
        for seed in seeds {
            let (a, b) = pair(kind, seed);
            let sum = |r: Result<Vec<Solid>, Error>, what: &str| -> f64 {
                let v = r.unwrap_or_else(|e| panic!("{kind} {seed} {what}: {e}"));
                assert!(v.iter().all(Solid::is_valid), "{kind} {seed} {what}: not sound");
                v.iter().map(Solid::volume).sum()
            };
            let (va, vb) = (a.volume(), b.volume());
            let [j, k, c, d] = [sum((&a + &b).build_vec(), "join"), sum((&a * &b).build_vec(), "common"), sum((&a - &b).build_vec(), "cut"), sum((&b - &a).build_vec(), "cut back")];
            let e = 2e-5 * (va + vb);
            assert!((j + k - va - vb).abs() < e && (c + k - va).abs() < e && (d + k - vb).abs() < e, "{kind} {seed}: {va} and {vb} make {j}, {k}, {c} and {d}");
        }
    }
}

#[test]
fn parts_of_many_steps() {
    for seed in 0..12 {
        let s = part(&mut Dice(seed * 977), 6).unwrap_or_else(|e| panic!("{seed}: {e}"));
        assert!(s.is_valid(), "{seed}");
        assert!((mesh(&s) - s.volume()).abs() < 0.02 * s.volume(), "{seed}: {} for {}", mesh(&s), s.volume());
    }
}

/// Every edge of a part rounded: this one has two places where surfaces touch
/// next to each other, which took turns for ever.
#[test]
fn every_edge_of_a_part() {
    let mut d = Dice(6 * 1000 + 6 * 77 + b'f' as u64);
    let n = d.n(4);
    let s = part(&mut d, n).unwrap();
    let r = s.fillet_edges(0.15, edges(&mut d, &s, 1000)).unwrap();
    assert!(r.is_valid() && r.volume() < s.volume());
    // And so it comes back from a file.
    let mut w = vec![];
    Solid::write_step([&r], &mut w).unwrap();
    let back = Solid::read_step(&mut &w[..]).unwrap();
    assert!(back.len() == 1 && (back[0].volume() - r.volume()).abs() < 1e-5 * r.volume(), "{} for {}", back[0].volume(), r.volume());
}

/// Made-up parts, measured by points all over them: what is as far from every
/// wall as it is thick must be gone, and nothing else.
#[test]
fn made_up_parts_by_points() {
    for (seed, step) in [(2, 1), (3, 0), (6, 0), (16, 0), (30, 0), (30, 1), (38, 0), (84, 0), (104, 0), (105, 1)] {
        let name = format!("part {seed} step {step}");
        let mut d = Dice(seed * 1000 + 5 * 77 + b's' as u64);
        let n = d.n(3);
        let s = part(&mut d, n).unwrap();
        let mut open = vec![];
        for _ in 0..=step {
            let n = 1 + d.n(2);
            open = faces(&mut d, &s, n);
        }
        let t = [0.2, 0.6][step];
        let ids: Vec<u64> = open.iter().map(|f| f.id()).collect();
        let r = s.shell(-t, open).unwrap_or_else(|e| panic!("{name}: {e}"));
        let b = s.body();
        let walls: Vec<_> = b.faces.iter().filter(|f| !ids.contains(&f.id)).collect();
        let (x, many) = (b.bbox(), 6000);
        let w = x.hi - x.lo;
        let (mut q, mut hit) = ([0.5f64; 3], 0);
        for _ in 0..many {
            for (q, a) in q.iter_mut().zip([0.8191725133961645, 0.6710436067037893, 0.5497004779019703]) {
                *q = (*q + a) % 1.0;
            }
            let p = x.lo + w * DVec3::from_array(q);
            hit += (b.at(p) == topo::Side::In && walls.iter().all(|f| f.nearest(p).distance(p) >= t)) as usize;
        }
        let all = w.x * w.y * w.z / many as f64;
        let (want, got) = (hit as f64 * all, s.volume() - r.volume());
        // (Corners are sharp in it and round by distance.)
        let off = 3.0 * (hit as f64).sqrt() * all;
        assert!(got > want - off - 0.03 * want && got < want + off, "{name}: {got} hollow, {want} by points");
    }
}

/// Walls outside, and faces moved, where faces vanish or run into each other
/// on the way: sound, and near what points tell.
#[test]
fn made_up_parts_grown() {
    for seed in [3, 10, 17, 19, 59, 79, 91, 119] {
        let mut d = Dice(seed * 1000 + 5 * 77 + b's' as u64);
        let n = d.n(3);
        let s = part(&mut d, n).unwrap();
        let open = faces(&mut d, &s, 1);
        let ids: Vec<u64> = open.iter().map(|f| f.id()).collect();
        let r = s.shell(0.4, open).unwrap_or_else(|e| panic!("{seed}: {e}"));
        assert!(r.is_valid(), "{seed}");
        let b = s.body();
        let walls: Vec<_> = b.faces.iter().filter(|f| !ids.contains(&f.id)).collect();
        let (x, many) = (b.bbox().grow(0.4), 8000);
        let w = x.hi - x.lo;
        let (mut q, mut hit) = ([0.5f64; 3], 0);
        for _ in 0..many {
            for (q, a) in q.iter_mut().zip([0.8191725133961645, 0.6710436067037893, 0.5497004779019703]) {
                *q = (*q + a) % 1.0;
            }
            let p = x.lo + w * DVec3::from_array(q);
            hit += (b.at(p) == topo::Side::Out && walls.iter().any(|f| f.nearest(p).distance(p) < 0.4)) as usize;
        }
        // (Round by distance where the wall is sharp, and past the open face.)
        let k = r.volume() / (hit as f64 * w.x * w.y * w.z / many as f64);
        assert!(k > 0.8 && k < 1.2, "{seed}: {k} of what points tell");
        for by in [-0.3, 0.3] {
            let g = s.offset(by, s.iter_face()).unwrap_or_else(|e| panic!("{seed} by {by}: {e}"));
            assert!(g.is_valid() && (g.volume() > s.volume()) == (by > 0.0), "{seed} by {by}");
        }
    }
}

/// Faces that lean: as much comes and goes as they sweep, also where edges
/// vanish or faces run into each other on the way.
#[test]
fn made_up_parts_drafted() {
    for seed in [0u64, 17, 34, 52, 58, 62, 66, 78, 83, 88, 90, 94, 97, 126, 136] {
        let mut d = Dice(seed * 1000 + 5 * 77 + b'd' as u64);
        let s = part(&mut d, 2).unwrap();
        let round = |f: &&Face| f.surface().is_some_and(|u| match u.kind {
            cadrum::SurfaceKind::Plane => u.axis_z.z.abs() < 1e-6,
            cadrum::SurfaceKind::Cylinder { .. } => u.axis_z.z.abs() > 0.999999,
            _ => false,
        });
        let ids: Vec<u64> = s.iter_face().filter(round).map(|f| f.id()).collect();
        for by in [2f64, -5.0] {
            let k = by.to_radians().tan();
            let (mut want, mut swept) = (0.0, 0.0);
            for f in s.body().faces.iter().filter(|f| ids.contains(&f.id)) {
                let t = f.tris(curve::Fine { chord: 1e-3, angle: 0.15, relative: true });
                for q in &t.t {
                    let p = q.map(|i| t.p[i as usize]);
                    let go = -(p[0].z + p[1].z + p[2].z) / 3.0 * k * (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5;
                    (want, swept) = (want + go, swept + go.abs());
                }
            }
            let r = s.draft_faces(&ids, DVec3::Z, DVec3::ZERO, DVec3::Z, by.to_radians()).unwrap_or_else(|e| panic!("{seed} by {by}: {e}"));
            assert!(r.iter().all(Solid::is_valid), "{seed} by {by}");
            let got = r.iter().map(Solid::volume).sum::<f64>() - s.volume();
            assert!((got - want).abs() < swept * 0.1, "{seed} by {by}: {got}, not {want}");
        }
    }
}
