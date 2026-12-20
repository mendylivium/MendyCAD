// One made-up pair: what its faces are (cargo run --example two -- <kind> <seed>).
use mendy_brep as cadrum;
#[allow(dead_code)]
mod s {
    use super::cadrum;
    include!("../tests/stress.in");
    pub fn chain(seed: u64, n: usize) {
        let s = part(&mut Dice(seed * 977), n).unwrap();
        let f = std::fs::File::create(std::env::temp_dir().join("chain.step")).unwrap();
        Solid::write_step([&s], &mut &f).unwrap();
        for f in &s.body().faces {
            println!("  area {:10.4} flip {} {:?}", f.props().area(), f.flip, f.s);
            for l in &f.loops { println!("     {}", l.iter().map(|c| format!("{:.3?}->{:.3?} {}", c.from().p.to_array(), c.to().p.to_array(), format!("{:?}", c.e.c).split([' ', '(']).next().unwrap())).collect::<Vec<_>>().join(" | ")); }
        }
    }
    pub fn look(kind: &str, seed: u64) {
        let mut d = Dice(seed * 1000 + kind.len() as u64 * 77 + kind.as_bytes()[0] as u64);
        let grid = kind == "grid"; let (a, b) = if kind == "long" { (far(&mut d), far(&mut d)) } else { (basic(&mut d, grid), basic(&mut d, grid)) };
        for (n, r) in [("a", Ok(vec![a.share()])), ("b", Ok(vec![b.share()])), ("a+b", (&a + &b).build_vec()), ("a*b", (&a * &b).build_vec()), ("a-b", (&a - &b).build_vec()), ("b-a", (&b - &a).build_vec())] {
            println!("== {n}");
            let r = match r { Ok(r) => r, Err(e) => { println!("  {e}"); continue } };
            for s in r {
                for f in &s.body().faces {
                    let t: f64 = { let t = f.tris(mendy_brep::curve::Fine { chord: 0.001, angle: 0.1, relative: true }); t.t.iter().map(|k| { let p = k.map(|i| t.p[i as usize]); (p[1] - p[0]).cross(p[2] - p[0]).length() * 0.5 }).sum() };
                    println!("  area {:10.4} mesh {t:10.4} flip {} {:?}", f.props().area(), f.flip, f.s);
                    for l in &f.loops { println!("     {}", l.iter().map(|c| format!("{:.3?}->{:.3?} {}", c.from().p.to_array(), c.to().p.to_array(), format!("{:?}", c.e.c).split([' ', '(']).next().unwrap())).collect::<Vec<_>>().join(" | ")); }
                }
            }
        }
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "chain" { return s::chain(a[2].parse().unwrap(), a[3].parse().unwrap()); }
    s::look(&a[1], a[2].parse().unwrap());
}
