//! Reads what `mendy-kernel`'s example `keep` wrote, and says what it found
//! otherwise than its list: `older folder`.
use mendy_brep::Solid;

fn main() {
    let dir = std::env::args().nth(1).unwrap();
    let only = std::env::args().nth(2);
    let (mut n, mut bad) = (0, 0);
    for l in std::fs::read_to_string(format!("{dir}/list.txt")).unwrap().lines() {
        let v: Vec<&str> = l.split('|').collect();
        if only.as_ref().is_some_and(|o| o != v[0]) {
            continue;
        }
        n += 1;
        let b = std::fs::read(format!("{dir}/{}.brep", v[0])).unwrap();
        let t = std::time::Instant::now();
        let say = match Solid::read_brep(&mut &b[..]) {
            Err(e) => format!("{e:?}"),
            Ok(s) => {
                let (vol, area): (f64, f64) = (s.iter().map(Solid::volume).sum(), s.iter().map(Solid::area).sum());
                let (want, wide): (f64, f64) = (v[1].parse().unwrap(), v[2].parse().unwrap());
                let faces: usize = s.iter().map(|s| s.iter_face().count()).sum();
                let m = Solid::mesh(&s, Default::default()).map(|m| m.indices.chunks_exact(3).map(|t| { let p = [0, 1, 2].map(|i| m.vertices[t[i] as usize]); p[0].dot(p[1].cross(p[2])) / 6.0 }).sum::<f64>()).unwrap_or(f64::NAN);
                let sound = s.iter().all(Solid::is_valid);
                if (vol - want).abs() < 1e-4 * want.abs().max(1.0) && (area - wide).abs() < 1e-4 * wide && faces.to_string() == v[3] && s.len().to_string() == v[4] && sound && (m - vol).abs() < 0.02 * vol.abs() + 1e-3 {
                    continue;
                }
                format!("volume {vol:.4}, not {want:.4}; area {area:.4}, not {wide:.4}; {faces} faces, not {}; {} bodies, not {}; mesh {m:.3}{}", v[3], s.len(), v[4], if sound { "" } else { "; not sound" })
            }
        };
        bad += 1;
        println!("{} ({:?}): {say}", v[0], t.elapsed());
    }
    println!("{bad} of {n} otherwise");
}
