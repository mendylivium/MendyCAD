//! Writes a sketch using fillet, offset and mirror, for visual checks.
use mendy_document::sketch::*;
use mendy_document::*;

fn main() {
    let mut s = Sketch::new();
    let v = DVec2::new;
    let top = s.add_point(v(0., 40.));
    let axis = s.add_line(ORIGIN, top, true);
    s.add_constraint(Constraint::Vertical(axis), v(0., 0.));
    let p = [v(10., 0.), v(50., 0.), v(50., 30.), v(10., 30.)].map(|q| s.add_point(q));
    let l = [0, 1, 2, 3].map(|i| s.add_line(p[i], p[(i + 1) % 4], false));
    for i in [0, 2] { s.add_constraint(Constraint::Horizontal(l[i]), v(0., 0.)); }
    for i in [1, 3] { s.add_constraint(Constraint::Vertical(l[i]), v(0., 0.)); }
    s.add_constraint(Constraint::Distance { a: p[0], b: p[1], value: 40., orient: DistOrient::Aligned }, v(30., -8.));
    s.solve();
    sketch_ops::fillet(&mut s, l[1], l[2], 8.).unwrap();
    println!("linked offset: {:?}", sketch_ops::offset(&mut s, l[0], 4., v(30., 15.)));
    let all: Vec<usize> = s.live_entities().filter(|e| !e.1.construction).map(|e| e.0).collect();
    sketch_ops::mirror(&mut s, &all, axis).unwrap();
    println!("{:?} dof {}", s.state(), s.report.dof);
    let mut d = Document::new("SketchTools");
    d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    std::fs::write(std::env::args().nth(1).unwrap(), d.to_json()).unwrap();
}
