//! Falling, and leaving out what is not needed.
use crate::shapes::*;
use crate::steady::{STEEL, fixed, meshed, model, near};
use mendy_fea::*;

#[test] fn a_rod_falls_on_its_end() {
    // What the books say of a rod that does not grow thicker: the stress is
    // density x speed of sound x speed, for two ways of the sound.
    let mat = Material { nu: 0., ..STEEL };
    let mut m = model(meshed(block(v(0., 0., 0.), v(8., 8., 100.)), 4.), vec![], vec![]);
    m.bodies[0].1 = Some(mat);
    let t = std::time::Instant::now();
    let a = fall(&m, &Fall { up: v(0., 0., 1.), speed: 2000., gravity: 0., most: 20_000 }, &|_, _| false).unwrap();
    let c = (mat.e / mat.density).sqrt();
    println!("{} nodes, {} steps, {:?}, back {:.0}", m.bodies[0].0.nodes.len(), a.steps, t.elapsed(), a.back);
    near("touched", a.touched.unwrap(), 200. / c, 0.08);
    // (All that comes down goes up again.)
    let push: f64 = a.push.windows(2).map(|w| w[1].1 * (w[1].0 - w[0].0)).sum::<f64>() + a.push[0].1 * a.push[0].0;
    near("push", push, 64. * 100. * mat.density * (2000. + a.back), 0.03);
    let i = m.bodies[0].0.nodes.iter().enumerate().min_by(|x, y| x.1.distance(v(4., 4., 50.)).total_cmp(&y.1.distance(v(4., 4., 50.)))).unwrap().0;
    near("stress", a.worst[0][i], mat.density * c * 2000., 0.15);
    assert!(a.back > 1700. && a.back <= 2010., "{}", a.back);
}

#[test] fn half_a_bracket() {
    let mut m = model(meshed(block(v(0., 0., 0.), v(80., 10., 40.)), 4.), vec![fixed(&[0])], vec![]);
    let n = m.bodies[0].0.nodes.iter().enumerate().filter(|p| p.1.x > 79.9 && (p.1.z - 20.).abs() < 4.).map(|p| p.0 as u32).collect::<Vec<_>>();
    m.loads = vec![Load::Nodes(n.iter().map(|i| (*i, 1. / n.len() as f64)).collect(), v(0., 0., -1000.))];
    let t = std::time::Instant::now();
    let a = lighten(&m, &Lighten { keep: 0.5, still: vec![], thick: 0., alike: vec![(v(40., 5., 20.), v(0., 1., 0.))], turns: 40 }, &|_, _| false).unwrap();
    println!("{} pieces, {:?}: left {:.3}, {:.3} times as soft, most {:.1}, {} triangles", a.worth.len(), t.elapsed(), a.left, a.softer, a.most, a.shape.len());
    near("left", a.left, 0.5, 0.06);
    // Half as thick would be twice as soft.
    assert!(a.softer > 1. && a.softer < 1.9);
    // Closed: every side there and back.
    let key = |p: DVec3| p.to_array().map(|x| (x * 1e6).round() as i64);
    let mut sides = std::collections::HashMap::<_, i32>::new();
    for t in &a.shape {
        for i in 0..3 {
            *sides.entry((key(t[i]), key(t[(i + 1) % 3]))).or_default() += 1;
        }
    }
    let open = sides.iter().filter(|(k, n)| sides.get(&(k.1, k.0)) != Some(n)).count();
    println!("  {open} open sides of {}", sides.len());
    assert_eq!(open, 0);
}

#[test] fn a_thin_bar_made_lighter_hangs_together() {
    for side in [3.3, 2.5] {
        let m = model(meshed(block(v(-40., -5., 0.), v(40., 5., 20.)), side), vec![fixed(&[0])], vec![Load::Force(vec![(0, 1)], v(0., 0., -200.))]);
        let a = lighten(&m, &Lighten { keep: 0.4, still: vec![], thick: 0., alike: vec![(v(0., 0., 0.), v(0., 1., 0.))], turns: 40 }, &|_, _| false).unwrap();
        println!("{side}: {} pieces: left {:.3}, {:.3} times as soft, most {:.1}", a.worth.len(), a.left, a.softer, a.most);
        assert!(a.left < 0.6 && a.softer < 3.5);
    }
}

#[test] fn wind_past_a_ball_and_a_cube() {
    // A ball in slow air: 1.09 at 100 (by the diameter); a cube in fast air:
    // about 1.05. (With 12 cells across the ball gives 1.26, with 14 1.24:
    // on finer ones it comes down to the book's.)
    for (name, s, re, want, off, times, across) in [("ball", globe(10., 24), 100., 1.09, 0.17, 1.5, 14.), ("cube", block(v(-10., -10., -10.), v(10., 10., 10.)), 40_000., 1.05, 0.2, 2.5, 14.)] {
        let t = std::time::Instant::now();
        let speed = re * 15. / 20.;
        let a = flow(&s, &Flow { wind: v(speed, 0., 0.), density: 1.2e-12, viscosity: 15., across, most: 900_000, times }, &|_, _| false).unwrap();
        println!("{name}: across {across} {} cells, {} steps, {:?}: drag {:.3} swing {:.3} force {:.3e} N area {:.1} Re {:.0}, highest pressure {:.2} of the wind's, {} lines", a.cells, a.steps, t.elapsed(), a.drag, a.swing, a.force.length(), a.area, a.reynolds, a.pressure.iter().copied().fold(0., f64::max) / (0.6e-12 * speed * speed), a.lines.len());
        assert!((a.drag / want - 1.).abs() < off, "{name} {}", a.drag);
        assert!(a.force.y.abs() + a.force.z.abs() < 0.1 * a.force.x);
    }
}
