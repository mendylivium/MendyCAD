//! Shaking, buckling and heat, against what the books say.
use crate::{shapes::*, steady::*};
use mendy_fea::*;
use std::f64::consts::PI;

const TELL: &dyn Fn(&str, f64) -> bool = &|_, _| false;

#[test] fn a_beam_rings() {
    let (l, b, h) = (200., 10., 16.);
    let m = model(meshed(block(v(0., 0., 0.), v(l, b, h)), 7.), vec![fixed(&[0])], vec![]);
    let t = std::time::Instant::now();
    let f = frequencies(&m, 4, TELL).unwrap();
    println!("rings {:?} mass {:.3?} {:?}", f.iter().map(|f| f.value).collect::<Vec<_>>(), f.iter().map(|f| f.mass).collect::<Vec<_>>(), t.elapsed());
    let thin = |k: f64, h: f64| k * k / (2. * PI * l * l) * (210_000. * h * h / 12. / 7.85e-9f64).sqrt();
    near("first", f[0].value, thin(1.8751, b), 0.01);
    near("second", f[1].value, thin(1.8751, h), 0.01);
    near("third", f[2].value, thin(4.6941, b), 0.02);
    near("its mass", f[0].mass.y, 0.613, 0.02);
}

#[test] fn one_that_flies() {
    let (l, b, h) = (200., 10., 16.);
    let m = model(meshed(block(v(0., 0., 0.), v(l, b, h)), 7.), vec![], vec![]);
    let f = frequencies(&m, 2, TELL).unwrap();
    println!("flies {:?}", f.iter().map(|f| f.value).collect::<Vec<_>>());
    assert!(f[..6].iter().all(|f| f.value < 1.));
    near("first", f[6].value, 4.73f64.powi(2) / (2. * PI * l * l) * (210_000. * b * b / 12. / 7.85e-9f64).sqrt(), 0.01);
}

#[test] fn a_column_buckles() {
    let (l, b, h) = (200., 6., 10.);
    let m = model(meshed(block(v(0., 0., 0.), v(l, b, h)), 5.), vec![fixed(&[0])], vec![Load::Force(vec![(0, 1)], v(-1., 0., 0.))]);
    let t = std::time::Instant::now();
    let f = buckling(&m, 2, TELL).unwrap();
    println!("buckles {:?} {:?}", f.iter().map(|f| f.value).collect::<Vec<_>>(), t.elapsed());
    let euler = |i: f64| PI * PI * 210_000. * i / (4. * l * l);
    near("first", f[0].value, euler(h * b * b * b / 12.), 0.01);
    near("second", f[1].value, euler(b * h * h * h / 12.), 0.01);
}

#[test] fn heat_goes_through() {
    let mesh = meshed(block(v(0., 0., 0.), v(50., 20., 10.)), 6.);
    let m = model(mesh, vec![], vec![]);
    // Straight from warm to cold.
    let w = warmth(&m, &[Heat::Held(vec![(0, 0)], 100.), Heat::Held(vec![(0, 1)], 20.)], &[], None, TELL).unwrap();
    near("watts", w[0].watts[0], 50e-3 * 200. * 80. / 50., 1e-6);
    m.bodies[0].0.nodes.iter().zip(&w[0].at[0]).for_each(|(p, t)| assert!((t - (100. - 1.6 * p.x)).abs() < 1e-4));
    near("flow", w[0].flow[0][0].x, 80_000., 1e-5);
    // Power in, air out.
    let w = warmth(&m, &[Heat::Power(vec![(0, 0)], 10.), Heat::Air(vec![(0, 1)], 500., 20.)], &[], None, TELL).unwrap();
    let t = |at: f64, w: &Warmth| { let p = m.bodies[0].0.nodes.iter().zip(&w.at[0]).filter(|x| (x.0.x - at).abs() < 1e-6); let (n, s) = p.fold((0., 0.), |a, x| (a.0 + 1., a.1 + x.1)); s / n };
    near("far end", t(50., &w[0]), 20. + 10. / (500e-6 * 200.), 1e-5);
    near("near end", t(0., &w[0]), 120. + 10. * 50. / (50e-3 * 200.), 1e-5);
    // Shining alone.
    let w = warmth(&m, &[Heat::Inside(0, 5.), Heat::Shine((0..6).map(|f| (0, f)).collect(), 0.8, 20.)], &[], None, TELL).unwrap();
    near("shines", w[0].at[0].iter().sum::<f64>() / w[0].at[0].len() as f64 + 273.15, (5. / (0.8 * 5.670374e-14 * 3400.) + 293.15f64.powi(4)).powf(0.25), 2e-3);
    // Over time, all of it as one: nearly no difference inside.
    let w = warmth(&m, &[Heat::Air((0..6).map(|f| (0, f)).collect(), 25., 20.)], &[], Some((1500., 150, 100.)), TELL).unwrap();
    let c = 7.85e-6 * 1e4 * 460.;
    near("cools", w[149].at[0][0], 20. + 80. * (-25e-6f64 * 3400. * 1500. / c).exp(), 0.01);
}
