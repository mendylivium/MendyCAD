//! Times Convert Mesh's stages on a binary STL: `cargo run --release -p mendy-meshfit --example time_stl -- file.stl [tol]`.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&args[1]).expect("read");
    let tol: f64 = args.get(2).and_then(|t| t.parse().ok()).unwrap_or(0.05);
    let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    let (mut pts, mut tris, mut at) = (vec![], vec![], HashMap::new());
    for k in 0..n {
        let o = 84 + k * 50 + 12;
        let mut t = [0u32; 3];
        for (j, v) in t.iter_mut().enumerate() {
            let f = |c: usize| f32::from_le_bytes(bytes[o + j * 12 + c * 4..o + j * 12 + c * 4 + 4].try_into().unwrap());
            let p = [f(0), f(1), f(2)];
            *v = *at.entry(p.map(f32::to_bits)).or_insert_with(|| {
                pts.push(p.map(f64::from));
                pts.len() as u32 - 1
            });
        }
        tris.push(t);
    }
    let start = Instant::now();
    let last = Mutex::new((None, start));
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let step = Mutex::new(Instant::now());
    let progress = |s: mendy_meshfit::watch::Stage, k: usize, _: usize| {
        if matches!(s, mendy_meshfit::watch::Stage::Joining | mendy_meshfit::watch::Stage::Building) {
            let mut t = step.lock().unwrap();
            println!("  {s:?} {k}: {:.1?}", t.elapsed());
            *t = Instant::now();
        }
        calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut l = last.lock().unwrap();
        if l.0 != Some(s) {
            if let Some(p) = l.0 {
                println!("{p:?}: {:.2?}", l.1.elapsed());
            }
            *l = (Some(s), Instant::now());
        }
    };
    let cancel = || false;
    let w = mendy_meshfit::watch::Watch::new(&cancel, &progress);
    let r = mendy_meshfit::reconstruct_watched(&pts, &tris, tol, &w);
    let l = last.lock().unwrap();
    println!("{:?}: {:.2?}", l.0, l.1.elapsed());
    println!("{} triangles, {} progress calls, total {:.2?}, faces {:?}", tris.len(), calls.into_inner(), start.elapsed(), r.as_ref().map(|r| (r.brep.faces.len(), r.brep.edges.len())).map_err(|e| e.to_string()));
}
