//! Bodies as OpenCASCADE writes them, for our own kernel to read (see
//! `kernel-brep/examples/older.rs`): `keep out 100 file.mendy...` makes the first
//! 100 made-up solids and those of each file, and says what each one measures.
#[allow(dead_code)]
mod s {
    include!("../../brep/tests/stress.in");
    pub fn made(seed: u64) -> Option<Solid> {
        let mut d = Dice(seed * 1000 + 463);
        let n = d.n(4);
        part(&mut d, n).ok()
    }
}
use cadrum::Solid;

fn put(out: &str, name: &str, v: &[Solid]) {
    let mut b = vec![];
    Solid::write_brep(v, &mut b).unwrap();
    std::fs::write(format!("{out}/{name}.brep"), b).unwrap();
    let (vol, area) = (v.iter().map(Solid::volume).sum::<f64>(), v.iter().map(Solid::area).sum::<f64>());
    println!("{name}|{vol:.6}|{area:.6}|{}|{}", v.iter().map(|s| s.iter_face().count()).sum::<usize>(), v.len());
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    for i in 0..a[1].parse().unwrap() {
        if let Some(s) = s::made(i) {
            put(&a[0], &format!("made{i}"), &[s]);
        }
    }
    for (i, p) in a[2..].iter().enumerate() {
        let Ok(d) = mendy_document::Document::from_json(&std::fs::read_to_string(p).unwrap()) else { continue };
        let mut k = mendy_kernel::Kernel::new();
        k.rebuild(&d, None);
        let mut step = vec![];
        if k.write_step(&mut step).is_err() {
            continue;
        }
        if let Ok(v) = Solid::read_step(&mut &step[..]) {
            let name: String = std::path::Path::new(p).file_stem().unwrap().to_string_lossy().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
            put(&a[0], &format!("{i}_{name}"), &v);
        }
    }
}
