// What a made-up fillet or chamfer works on: seams <kind> <seed> <edges 1|2|4>
use mendy_brep as cadrum;
#[allow(dead_code)]
mod s {
    use super::cadrum;
    include!("../tests/stress.in");
    pub fn look(kind: &str, seed: u64, step: usize) {
        let mut d = Dice(seed * 1000 + kind.len() as u64 * 77 + kind.as_bytes()[0] as u64);
        let n = d.n(4);
        let s = part(&mut d, n).unwrap();
        if std::env::var("ALL").is_ok() { for f in &s.body().faces { println!("   flip {} area {:.4} {:?}", f.flip, f.props().area(), f.s);
            for l in &f.loops { println!("      {}", l.iter().map(|c| format!("{:.3?}->{:.3?} {}", c.from().p.to_array(), c.to().p.to_array(), format!("{:?}", c.e.c).split([' ', '(']).next().unwrap())).collect::<Vec<_>>().join(" | ")); } } }
        for (i, n) in [1, 2, 4].into_iter().enumerate() {
            let e = edges(&mut d, &s, n);
            let r = [0.2, 0.5, 1.0][d.n(3)];
            if i != step { continue; }
            println!("size {r}");
            for e in &e {
                println!("edge {:?} {:?} {}", e.start_point(), e.end_point(), format!("{:?}", e).chars().take(0).collect::<String>());
                for f in &s.body().faces {
                    if f.cos().any(|c| c.e.near(mid(e)).1 < 2e-3) {
                        println!("   flip {} area {:.4} {:?}", f.flip, f.props().area(), f.s);
                        for l in &f.loops { println!("      {}", l.iter().map(|c| format!("{:.3?}->{:.3?} {}", c.from().p.to_array(), c.to().p.to_array(), format!("{:?}", c.e.c).split([' ', '(']).next().unwrap())).collect::<Vec<_>>().join(" | ")); }
                    }
                }
                eprintln!("ALONE"); println!("   alone: {:?}", (if kind == "fillet" { s.fillet_edges(r, [*e]) } else { s.chamfer_edges(r, [*e]) }).map(|s| (s.volume(), s.is_valid())));
            }
        }
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    s::look(&a[1], a[2].parse().unwrap(), a[3].parse().unwrap());
}
