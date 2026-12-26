use crate::shapes::*;
use mendy_fea::{Fineness, Mesh, Shape, divide};
use std::f64::consts::PI;

/// Divided, whole, with its volume and the areas of its faces.
fn check(name: &str, s: Shape, size: f64, volume: f64, areas: &[f64], near: f64) -> Mesh {
    let t = std::time::Instant::now();
    let m = divide(s, Fineness { size, least: size / 12., off: 0.12 }, 400_000, &|| false).unwrap();
    let (worst, flat) = m.quality();
    let mut a = vec![0.; areas.len()];
    let mut closed = std::collections::HashMap::new();
    for (s, f) in m.skin.iter().zip(&m.face) {
        let p = s.map(|i| m.nodes[i as usize]);
        a[*f as usize] += mendy_fea::element::TRIANGLE.iter().map(|g| mendy_fea::element::side(&p, g.0).1.length() * g.1 / 2.).sum::<f64>();
        for k in 0..3 { *closed.entry((s[k], s[(k + 1) % 3])).or_insert(0) += 1; }
    }
    println!("{name}: {} tets {} nodes, worst {worst:.3}, flat {flat}, volume {:.4} of {volume:.4}, areas {a:.2?} of {areas:.2?}, {:?}", m.tets.len(), m.nodes.len(), m.volume(), t.elapsed());
    assert!(closed.iter().all(|((a, b), n)| *n == 1 && closed.get(&(*b, *a)) == Some(&1)), "{name}: the outside is not closed");
    assert!((m.volume() / volume - 1.).abs() < near, "{name}: volume");
    for (a, b) in a.iter().zip(areas) { assert!((a - b).abs() < near * areas.iter().sum::<f64>(), "{name}: areas"); }
    assert!(worst > 0.01, "{name}: a flat piece");
    m
}

#[test] fn blocks_and_plates() {
    check("block", block(v(0., 0., 0.), v(40., 20., 10.)), 5., 8000., &[200., 200., 400., 400., 800., 800.], 1e-9);
    check("plate", block(v(0., 0., 0.), v(100., 60., 1.5)), 5., 9000., &[90., 90., 150., 150., 6000., 6000.], 1e-9);
}

#[test] fn round_ones() {
    check("rod", pipe(60., 10., 0., 96), 5., PI * 100. * 60., &[PI * 100., PI * 100., PI * 20. * 60., 0.], 2e-3);
    check("pipe", pipe(60., 10., 8.5, 96), 5., PI * (100. - 72.25) * 60., &[PI * 27.75, PI * 27.75, PI * 20. * 60., PI * 17. * 60.], 3e-3);
    check("globe", globe(10., 64), 4., 4. / 3. * PI * 1000., &[4. * PI * 100.], 6e-3);
}

#[test] fn a_plate_with_a_hole() {
    check("quarter", quarter(50., 5., 4., 24), 6., (2500. - PI * 25. / 4.) * 4., &[180., 200., 180., 200., 2500. - PI * 25. / 4., 2500. - PI * 25. / 4., PI * 2.5 * 4.], 2e-3);
}
