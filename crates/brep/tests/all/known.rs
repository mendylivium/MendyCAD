//! Shapes whose volume, area and inside are known from a formula, each taken
//! through everything: is it whole, what it measures, what is in it, its
//! triangles, the same turned and mirrored, and the same out of a STEP file.

use super::help::mesh_volume;
use glam::DVec3;
use mendy_brep::boolean::{Op, combine};
use mendy_brep::*;
use std::f64::consts::PI;

type P = [f64; 3];

/// What one shape should be.
struct Known<'a> {
    name: &'a str,
    s: Result<Solid, Error>,
    volume: f64,
    /// 0: not asked.
    area: f64,
    /// How far off the numbers may be, for their size. (What is fitted, such
    /// as a thread, is never quite exact.)
    off: f64,
    inside: &'a [P],
    outside: &'a [P],
}

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}
fn op(a: &Solid, b: &Solid, o: Op) -> Result<Solid, Error> {
    combine(a.body(), b.body(), o).map(|m| m.body.into()).map_err(Error::Boolean)
}
pub fn cut(a: &Solid, b: &Solid) -> Result<Solid, Error> {
    op(a, b, Op::Cut)
}
fn rod(r: f64, h: f64) -> Solid {
    Solid::cylinder(r, DVec3::Z * h)
}
fn block(a: f64, b: f64, c: f64) -> Solid {
    Solid::cube(DVec3::ZERO, v(a, b, c))
}
fn poly(p: &[P]) -> Vec<Edge> {
    let p: Vec<DVec3> = p.iter().map(|p| (*p).into()).collect();
    Edge::polygon(&p).unwrap()
}
fn ring(r: f64, z: f64) -> Vec<Edge> {
    vec![Edge::circle(r, DVec3::Z).unwrap().translate(DVec3::Z * z)]
}
fn on(s: &Solid, f: impl Fn(DVec3) -> bool) -> Vec<Edge> {
    s.iter_edge().filter(|e| f(e.body_mid())).map(Edge::share).collect()
}
trait Mid {
    fn body_mid(&self) -> DVec3;
}
impl Mid for Edge {
    /// Half way along it.
    fn body_mid(&self) -> DVec3 {
        let p = self.approximation_segments(Tessellation { deflection_linear: 1e-3, deflection_angular: 0.05, relative_linear: false });
        if p.len() == 2 { (p[0] + p[1]) / 2.0 } else { p[p.len() / 2] }
    }
}

/// Everything wrong with one.
fn wrong(k: &Known) -> Vec<String> {
    let mut bad = vec![];
    let mut say = |t: String| bad.push(format!("{}: {t}", k.name));
    let s = match &k.s {
        Ok(s) => s,
        Err(e) => return vec![format!("{}: {e}", k.name)],
    };
    let mut measure = |s: &Solid, how: &str| {
        if !s.is_valid() || !s.is_closed() {
            say(format!("{how}not whole"));
        }
        if (s.volume() - k.volume).abs() > k.off * k.volume {
            say(format!("{how}volume {} for {}", s.volume(), k.volume));
        }
        if k.area > 0.0 && (s.area() - k.area).abs() > k.off * k.area {
            say(format!("{how}area {} for {}", s.area(), k.area));
        }
    };
    measure(s, "");
    let m = v(3.0, -2.0, 1.0);
    measure(&s.share().rotate(v(1.0, 2.0, 3.0), m, 0.7).translate(v(100.0, -40.0, 7.0)), "turned: ");
    measure(&s.share().mirror(v(5.0, 0.0, 0.0), m), "mirrored: ");
    let mut f = vec![];
    match Solid::write_step([s], &mut f).and_then(|_| Solid::read_step(&mut &f[..])) {
        Ok(b) if b.len() == 1 => measure(&b[0], "read back: "),
        Ok(b) => say(format!("read back as {} bodies", b.len())),
        Err(e) => say(format!("read back: {e}")),
    }
    for (p, want) in k.inside.iter().map(|p| (p, true)).chain(k.outside.iter().map(|p| (p, false))) {
        if s.contains((*p).into()) != want {
            say(format!("{p:?} is taken for {}", if want { "outside" } else { "inside" }));
        }
    }
    let t = mesh_volume(s.body(), k.name);
    if (t - k.volume).abs() > 0.03 * k.volume {
        say(format!("its triangles hold {t} for {}", k.volume));
    }
    bad
}

fn all(list: Vec<Known>) {
    let bad: Vec<String> = list.iter().flat_map(wrong).collect();
    assert!(bad.is_empty(), "{} of {} shapes:\n{}", bad.len(), list.len(), bad.join("\n"));
}

const EXACT: f64 = 1e-8;

#[test]
fn plain() {
    let cap = PI * 9.0 * (10.0 - 1.0);
    all(vec![
        Known { name: "box", s: Ok(block(40.0, 30.0, 20.0)), volume: 24000.0, area: 5200.0, off: EXACT, inside: &[[1.0, 1.0, 1.0], [39.9, 29.9, 19.9]], outside: &[[40.1, 5.0, 5.0], [-0.1, 5.0, 5.0]] },
        Known { name: "rod", s: Ok(rod(5.0, 12.0)), volume: 300.0 * PI, area: 170.0 * PI, off: EXACT, inside: &[[0.0, 0.0, 6.0], [3.5, 3.5, 11.9]], outside: &[[3.6, 3.6, 6.0], [0.0, 0.0, 12.1]] },
        Known { name: "cone", s: Ok(Solid::cone(6.0, 0.0, DVec3::Z * 8.0)), volume: 96.0 * PI, area: 96.0 * PI, off: EXACT, inside: &[[0.0, 0.0, 7.9], [5.8, 0.0, 0.1]], outside: &[[3.1, 0.0, 4.0]] },
        Known { name: "cut cone", s: Ok(Solid::cone(6.0, 3.0, DVec3::Z * 4.0)), volume: PI * 4.0 / 3.0 * 63.0, area: PI * (45.0 + 9.0 * 5.0), off: EXACT, inside: &[[4.4, 0.0, 2.0]], outside: &[[4.6, 0.0, 2.0]] },
        Known { name: "ball", s: Ok(Solid::sphere(7.0)), volume: 4.0 / 3.0 * PI * 343.0, area: 196.0 * PI, off: EXACT, inside: &[[4.0, 4.0, 4.0]], outside: &[[4.1, 4.1, 4.1]] },
        Known { name: "ring", s: Ok(Solid::torus(10.0, 3.0, DVec3::Z)), volume: 180.0 * PI * PI, area: 120.0 * PI * PI, off: EXACT, inside: &[[10.0, 0.0, 2.9], [0.0, -7.1, 0.0]], outside: &[[0.0, 0.0, 0.0], [12.5, 0.0, 2.0]] },
        // A ball with its top cut off, and that top.
        Known { name: "cut ball", s: cut(&Solid::sphere(10.0), &Solid::cube(v(-20.0, -20.0, 7.0), v(20.0, 20.0, 20.0))), volume: 4000.0 / 3.0 * PI - cap, area: 0.0, off: EXACT, inside: &[[0.0, 0.0, 6.9]], outside: &[[0.0, 0.0, 7.1]] },
        Known { name: "cap", s: op(&Solid::sphere(10.0), &Solid::cube(v(-20.0, -20.0, 7.0), v(20.0, 20.0, 20.0)), Op::Common), volume: cap, area: 60.0 * PI + 51.0 * PI, off: EXACT, inside: &[[0.0, 0.0, 9.9]], outside: &[[0.0, 0.0, 6.9]] },
    ]);
}

#[test]
fn extruded_and_turned() {
    let hex: Vec<P> = (0..6).map(|i| { let a = i as f64 * PI / 3.0; [10.0 * a.cos(), 10.0 * a.sin(), 0.0] }).collect();
    let star: Vec<P> = (0..10).map(|i| { let (a, r) = (i as f64 * PI / 5.0, if i % 2 == 0 { 10.0 } else { 4.0 }); [r * a.cos(), r * a.sin(), 0.0] }).collect();
    let mut frame = poly(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 20.0, 0.0], [0.0, 20.0, 0.0]]);
    frame.extend(poly(&[[5.0, 5.0, 0.0], [25.0, 5.0, 0.0], [25.0, 15.0, 0.0], [5.0, 15.0, 0.0]]));
    // Half of a 6 x 4 ellipse: points at equal angles of its formula, so
    // that a closed spline through them is the ellipse to 1e-5.
    let ellipse = |x: f64| Edge::bspline(&(0..96).map(|i| { let a = i as f64 * PI / 48.0; v(x + 6.0 * a.cos(), 4.0 * a.sin(), 0.0) }).collect::<Vec<_>>(), BSplineEnd::Periodic).unwrap();
    // A vase: r = 5 + sin z turned about z, from 0 to 2 pi.
    let wave = Edge::bspline(&(0..=80).map(|i| { let z = i as f64 * PI / 40.0; v(5.0 + z.sin(), 0.0, z) }).collect::<Vec<_>>(), BSplineEnd::Clamped { start: v(1.0, 0.0, 1.0), end: v(1.0, 0.0, 1.0) });
    let vase = wave.and_then(|w| {
        let (a, b) = (w.start_point(), w.end_point());
        Solid::revolve(&[w, Edge::line(b, v(0.0, 0.0, 2.0 * PI))?, Edge::line(v(0.0, 0.0, 2.0 * PI), DVec3::ZERO)?, Edge::line(DVec3::ZERO, a)?], DVec3::ZERO, DVec3::Z, 2.0 * PI)
    });
    let l = [[10.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 0.0, 3.0], [13.0, 0.0, 3.0], [13.0, 0.0, 9.0], [10.0, 0.0, 9.0]];
    let turned = PI * (400.0 - 100.0) * 3.0 + PI * (169.0 - 100.0) * 6.0;
    all(vec![
        Known { name: "hexagon", s: Solid::extrude(&poly(&hex), DVec3::Z * 5.0), volume: 750.0 * 3f64.sqrt(), area: 300.0 * 3f64.sqrt() + 300.0, off: EXACT, inside: &[[0.0, 8.6, 2.0]], outside: &[[0.0, 8.7, 2.0]] },
        Known { name: "star", s: Solid::extrude(&poly(&star), DVec3::Z * 5.0), volume: 5.0 * 5.0 * 40.0 * (PI / 5.0).sin(), area: 0.0, off: EXACT, inside: &[[9.9, 0.0, 1.0]], outside: &[[-9.0, 0.0, 1.0], [5.0, 3.7, 1.0]] },
        Known { name: "frame", s: Solid::extrude(&frame, DVec3::Z * 4.0), volume: 1600.0, area: 800.0 + 400.0 + 240.0, off: EXACT, inside: &[[2.0, 2.0, 2.0]], outside: &[[15.0, 10.0, 2.0]] },
        Known { name: "leaning", s: Solid::extrude(&poly(&hex), v(7.0, 0.0, 5.0)), volume: 750.0 * 3f64.sqrt(), area: 0.0, off: EXACT, inside: &[[16.0, 0.0, 4.9]], outside: &[[-8.0, 0.0, 4.9]] },
        Known { name: "flanged bush", s: Solid::revolve(&poly(&l), DVec3::ZERO, DVec3::Z, 2.0 * PI), volume: turned, area: 0.0, off: EXACT, inside: &[[0.0, 12.0, 8.0]], outside: &[[0.0, 14.0, 8.0], [0.0, 9.9, 2.0]] },
        Known { name: "a third of it", s: Solid::revolve(&poly(&l), DVec3::ZERO, DVec3::Z, 2.0 * PI / 3.0), volume: turned / 3.0, area: 0.0, off: EXACT, inside: &[[0.0, 12.0, 8.0]], outside: &[[0.0, -12.0, 8.0]] },
        Known { name: "elliptic bar", s: Solid::extrude(&[ellipse(0.0)], DVec3::Z * 10.0), volume: 240.0 * PI, area: 0.0, off: 1e-6, inside: &[[5.9, 0.0, 5.0], [0.0, -3.9, 5.0]], outside: &[[4.5, 3.0, 5.0]] },
        // (Pappus: the area times the way of its middle.)
        Known { name: "elliptic ring", s: Solid::revolve(&[ellipse(15.0)], DVec3::ZERO, DVec3::Y, 2.0 * PI), volume: 24.0 * PI * 30.0 * PI, area: 0.0, off: 1e-6, inside: &[[0.0, 3.9, 15.0], [-20.9, 0.0, 0.0]], outside: &[[0.0, 0.0, 8.9]] },
        Known { name: "elliptic elbow", s: Solid::revolve(&[ellipse(15.0)], DVec3::ZERO, DVec3::Y, PI / 2.0), volume: 24.0 * PI * 7.5 * PI, area: 0.0, off: 1e-6, inside: &[[10.0, 0.0, -10.0]], outside: &[[-10.0, 0.0, 10.0]] },
        // The integral of pi (5 + sin z)^2.
        Known { name: "vase", s: vase, volume: PI * (50.0 * PI + PI), area: 0.0, off: 1e-6, inside: &[[5.9, 0.0, PI / 2.0]], outside: &[[0.0, 4.1, PI * 1.5]] },
    ]);
}

#[test]
fn cut_and_joined() {
    let b = block(40.0, 30.0, 20.0);
    let hole = |r: f64, x: f64, y: f64| rod(r, 60.0).translate(v(x, y, -20.0));
    let mut plate = block(80.0, 80.0, 5.0);
    for i in 0..9 {
        plate = cut(&plate, &hole(4.0, 20.0 + 20.0 * (i % 3) as f64, 20.0 + 20.0 * (i / 3) as f64)).unwrap();
    }
    let x = |r: f64| Solid::cylinder(r, DVec3::X * 60.0).translate(DVec3::X * -30.0);
    let y = |r: f64| Solid::cylinder(r, DVec3::Y * 60.0).translate(DVec3::Y * -30.0);
    let box2 = block(40.0, 30.0, 20.0).translate(v(20.0, 10.0, 5.0));
    // A round hole through a ball leaves as much as a ball of the height.
    let bead = cut(&Solid::sphere(10.0), &rod(6.0, 40.0).translate(DVec3::Z * -20.0));
    all(vec![
        Known { name: "hole", s: cut(&b, &hole(6.0, 20.0, 15.0)), volume: 24000.0 - 720.0 * PI, area: 5200.0 - 72.0 * PI + 240.0 * PI, off: EXACT, inside: &[[20.0, 21.1, 10.0]], outside: &[[20.0, 15.0, 10.0]] },
        Known { name: "nine holes", s: Ok(plate), volume: 32000.0 - 720.0 * PI, area: 0.0, off: EXACT, inside: &[[30.0, 30.0, 1.0]], outside: &[[20.0, 20.0, 1.0], [60.0, 60.0, 1.0]] },
        Known { name: "hole on an edge", s: cut(&b, &hole(6.0, 40.0, 15.0)), volume: 24000.0 - 360.0 * PI, area: 0.0, off: EXACT, inside: &[[33.9, 15.0, 10.0]], outside: &[[34.1, 15.0, 10.0]] },
        Known { name: "hole on a corner", s: cut(&b, &hole(6.0, 40.0, 30.0)), volume: 24000.0 - 180.0 * PI, area: 5200.0 - 18.0 * PI - 240.0 + 60.0 * PI, off: EXACT, inside: &[[35.0, 25.0, 10.0]], outside: &[[36.0, 26.0, 10.0]] },
        Known { name: "boss and hole", s: op(&b, &rod(8.0, 35.0).translate(v(20.0, 15.0, 0.0)), Op::Join).and_then(|s| cut(&s, &hole(5.0, 20.0, 15.0))), volume: 24000.0 + 960.0 * PI - 25.0 * 35.0 * PI, area: 0.0, off: EXACT, inside: &[[27.0, 15.0, 30.0]], outside: &[[20.0, 15.0, 30.0]] },
        Known { name: "boxes joined", s: op(&b, &box2, Op::Join), volume: 48000.0 - 20.0 * 20.0 * 15.0, area: 0.0, off: EXACT, inside: &[[30.0, 20.0, 10.0], [59.0, 39.0, 24.0]], outside: &[[10.0, 35.0, 10.0]] },
        Known { name: "what boxes share", s: op(&b, &box2, Op::Common), volume: 6000.0, area: 2.0 * (400.0 + 300.0 + 300.0), off: EXACT, inside: &[[30.0, 20.0, 10.0]], outside: &[[10.0, 10.0, 10.0]] },
        Known { name: "two rods crossing", s: op(&x(5.0), &y(5.0), Op::Common), volume: 16.0 / 3.0 * 125.0, area: 400.0, off: 1e-7, inside: &[[3.4, 3.4, 3.4]], outside: &[[3.6, 3.6, 3.6]] },
        Known { name: "three rods crossing", s: op(&x(5.0), &y(5.0), Op::Common).and_then(|s| op(&s, &rod(5.0, 60.0).translate(DVec3::Z * -30.0), Op::Common)), volume: 8.0 * (2.0 - 2f64.sqrt()) * 125.0, area: 0.0, off: 1e-7, inside: &[[3.5, 3.5, 0.0]], outside: &[[3.6, 3.6, 0.0]] },
        Known { name: "bead", s: bead, volume: 4.0 / 3.0 * PI * 512.0, area: 4.0 * PI * 8.0 * 16.0, off: EXACT, inside: &[[8.0, 0.0, 0.0]], outside: &[[0.0, 0.0, 0.0], [0.0, 0.0, 9.0]] },
        Known { name: "void", s: cut(&b, &Solid::sphere(5.0).translate(v(20.0, 15.0, 10.0))), volume: 24000.0 - 500.0 / 3.0 * PI, area: 5200.0 + 100.0 * PI, off: EXACT, inside: &[[20.0, 15.0, 15.1]], outside: &[[20.0, 15.0, 14.9]] },
        Known { name: "groove", s: cut(&rod(10.0, 20.0), &Solid::torus(10.0, 3.0, DVec3::Z).translate(DVec3::Z * 10.0)), volume: 2000.0 * PI - 2.0 * PI * (4.5 * PI * 10.0 - 18.0), area: 0.0, off: EXACT, inside: &[[6.9, 0.0, 10.0]], outside: &[[7.1, 0.0, 10.0]] },
    ]);
}

#[test]
fn dressed() {
    let b = block(40.0, 30.0, 20.0);
    let q = 1.0 - PI / 4.0;
    let up = on(&b, |p| p.x == 40.0 && p.y == 30.0);
    let top = |s: &Solid, z: f64| on(s, |p| (p.z - z).abs() < 1e-9);
    let post = rod(10.0, 20.0);
    let r: f64 = 3.0;
    let open = |s: &Solid, z: f64| -> Vec<u64> { s.iter_face().filter(|f| (f.center().z - z).abs() < 1e-9).map(Face::id).collect() };
    let shell = |s: &Solid, z: f64, t: f64| { let o = open(s, z); s.shell(t, s.iter_face().filter(|f| o.contains(&f.id()))) };
    let sides: Vec<u64> = b.iter_face().filter(|f| (f.center().z - 10.0).abs() < 1e-9).map(Face::id).collect();
    let tan = 5f64.to_radians().tan();
    let (a0, b0, a1, b1) = (40.0, 30.0, 40.0 - 40.0 * tan, 30.0 - 40.0 * tan);
    all(vec![
        Known { name: "one edge round", s: b.fillet_edges(4.0, &up), volume: 24000.0 - 16.0 * q * 20.0, area: 0.0, off: EXACT, inside: &[[38.8, 28.8, 5.0]], outside: &[[38.9, 28.9, 5.0]] },
        Known { name: "a radius that grows", s: b.fillet_edges_radii(up.iter().map(|e| (e, 2.0, 6.0))), volume: 24000.0 - q * 20.0 * (4.0 + 12.0 + 36.0) / 3.0, area: 0.0, off: 1e-7, inside: &[[39.3, 29.3, 0.1]], outside: &[[39.5, 29.5, 10.0]] },
        Known { name: "one edge bevelled", s: b.chamfer_edges(4.0, &up), volume: 24000.0 - 160.0, area: 0.0, off: EXACT, inside: &[[37.9, 27.9, 5.0]], outside: &[[38.1, 28.1, 5.0]] },
        Known { name: "two distances", s: b.chamfer_edges_two(4.0, 2.0, false, false, &up), volume: 24000.0 - 80.0, area: 0.0, off: EXACT, inside: &[[37.0, 27.9, 5.0]], outside: &[[39.5, 29.5, 5.0]] },
        // The integral of pi (7 + sqrt(9 - z^2))^2 above a plain rod.
        Known { name: "round rim", s: post.fillet_edges(r, &top(&post, 20.0)), volume: 17.0 * 100.0 * PI + PI * (r * 49.0 + 7.0 * PI * r * r / 2.0 + 2.0 / 3.0 * r.powi(3)), area: 0.0, off: EXACT, inside: &[[0.0, 0.0, 19.9]], outside: &[[9.8, 0.0, 19.8]] },
        Known { name: "bevelled rim", s: post.chamfer_edges(2.0, &top(&post, 20.0)), volume: 2000.0 * PI - PI * (200.0 - 2.0 / 3.0 * (100.0 + 80.0 + 64.0)), area: 0.0, off: EXACT, inside: &[[8.9, 0.0, 19.0]], outside: &[[9.1, 0.0, 19.0]] },
        Known { name: "hollow box", s: shell(&b, 20.0, -2.0), volume: 24000.0 - 36.0 * 26.0 * 18.0, area: 0.0, off: EXACT, inside: &[[1.0, 15.0, 10.0], [20.0, 15.0, 1.0]], outside: &[[20.0, 15.0, 2.1]] },
        Known { name: "cup", s: shell(&post, 20.0, -1.0), volume: 2000.0 * PI - 81.0 * 19.0 * PI, area: 0.0, off: EXACT, inside: &[[9.5, 0.0, 10.0]], outside: &[[8.9, 0.0, 1.1]] },
        Known { name: "drafted", s: b.draft_faces(&sides, DVec3::Z, DVec3::ZERO, DVec3::Z, 5f64.to_radians()).map(|mut v| v.remove(0)), volume: 20.0 / 6.0 * (a0 * b0 + a1 * b1 + (a0 + a1) * (b0 + b1)), area: 0.0, off: EXACT, inside: &[[20.0, 15.0, 19.0]], outside: &[[0.5, 15.0, 19.0]] },
    ]);
}

#[test]
fn swept_and_lofted() {
    let sq = |a: f64, z: f64| poly(&[[-a, -a, z], [a, -a, z], [a, a, z], [-a, a, z]]);
    let circle = |at: DVec3, n: DVec3, r: f64| vec![Edge::circle(r, n).unwrap().translate(at)];
    // Screws: the area in a plane through the axis, gone round the axis as
    // far as its middle goes (for any pitch).
    let turns = 3.0;
    let helix = [Edge::helix(10.0, 4.0, 4.0 * turns, DVec3::Z, DVec3::X).unwrap()];
    let tooth = poly(&[[8.0, 0.0, -1.5], [10.0, 0.0, -0.5], [10.0, 0.0, 0.5], [8.0, 0.0, 1.5]]);
    // Its area, and how far its middle is: a strip 1 wide and two corners.
    let (ta, tc) = (4.0, (2.0 * 9.0 + 2.0 * (8.0 + 2.0 / 3.0)) / 4.0);
    let thread = Solid::sweep(&tooth, &helix, ProfileOrient::Up(DVec3::Z));
    let bolt = thread.as_ref().map_err(|e| Error::Boolean(e.to_string())).and_then(|t| op(&rod(8.2, 24.0).translate(DVec3::Z * -6.0), t, Op::Join));
    // What of the tooth is outside the rod of 8.2: less a strip 0.2 high.
    let (sa, sc) = (0.2 * (3.0 + 2.8) / 2.0, 8.0 + 0.2 / 3.0 * (3.0 + 2.0 * 2.8) / (3.0 + 2.8));
    let tooth_out = 2.0 * PI * turns * (ta * tc - sa * sc);
    let wire = circle(v(10.0, 0.0, 0.0), DVec3::Y, 0.8);
    all(vec![
        Known { name: "pyramid's foot", s: Solid::loft([sq(10.0, 0.0), sq(5.0, 12.0)].iter(), true), volume: 4.0 * (400.0 + 200.0 + 100.0), area: 0.0, off: EXACT, inside: &[[7.4, 0.0, 6.0]], outside: &[[7.6, 0.0, 6.0]] },
        Known { name: "pyramid", s: Solid::loft_tips(&[sq(10.0, 0.0)], true, None, Some(v(0.0, 0.0, 12.0))), volume: 1600.0, area: 0.0, off: EXACT, inside: &[[0.0, 0.0, 11.9]], outside: &[[5.1, 0.0, 6.0]] },
        Known { name: "lofted rings", s: Solid::loft([ring(6.0, 0.0), ring(3.0, 4.0)].iter(), true), volume: PI * 4.0 / 3.0 * 63.0, area: 0.0, off: 1e-6, inside: &[[4.4, 0.0, 2.0]], outside: &[[4.6, 0.0, 2.0]] },
        Known { name: "thread", s: thread, volume: 2.0 * PI * turns * ta * tc, area: 0.0, off: 1e-5, inside: &[[9.0, 0.0, 0.0], [-9.0, 0.0, 2.0]], outside: &[[9.0, 0.0, 2.0]] },
        Known { name: "screw", s: bolt, volume: PI * 8.2 * 8.2 * 24.0 + tooth_out, area: 0.0, off: 1e-4, inside: &[[0.0, 0.0, 0.0], [9.0, 0.0, 4.0]], outside: &[[9.0, 0.0, 2.0]] },
        Known { name: "coil", s: Solid::sweep(&wire, &helix, ProfileOrient::Up(DVec3::Z)), volume: PI * 0.64 * 2.0 * PI * 10.0 * turns, area: 0.0, off: 1e-5, inside: &[[-10.0, 0.0, 2.0], [10.0, 0.0, 4.5]], outside: &[[10.0, 0.0, 2.0], [0.0, 0.0, 6.0]] },
    ]);
}

/// Every place along a coil is in it, and in what is cut from it.
#[test]
fn all_along_a_coil() {
    let helix = [Edge::helix(10.0, 4.0, 40.0, DVec3::Z, DVec3::X).unwrap()];
    let s = Solid::sweep(&[Edge::circle(0.8, DVec3::Y).unwrap().translate(DVec3::X * 10.0)], &helix, ProfileOrient::Up(DVec3::Z)).unwrap();
    for i in 1..160 {
        let a = i as f64 * PI / 8.0;
        let p = v(10.0 * a.cos(), 10.0 * a.sin(), 2.0 * a / PI);
        assert!(s.contains(p) && s.contains(p + DVec3::Z * 0.7) && !s.contains(p + DVec3::Z * 0.9) && !s.contains(p + DVec3::Z * 2.0), "{i}: {p}");
    }
    // Ground flat at its ends, as a pressure spring is.
    let flat = op(&s, &Solid::cube(v(-20.0, -20.0, 2.0), v(20.0, 20.0, 38.0)), Op::Common).unwrap();
    assert!(flat.is_valid());
    let b = flat.bounding_box();
    assert!((b[0].z - 2.0).abs() < 1e-6 && (b[1].z - 38.0).abs() < 1e-6 && (b[1].x - 10.8).abs() < 0.01 && (b[0].y + 10.8).abs() < 0.01, "{b:?}");
    // Nine turns, all but what the ground ends lack.
    let turn = PI * 0.64 * 2.0 * PI * 10.0;
    assert!(flat.volume() > 8.9 * turn && flat.volume() < 9.1 * turn, "{} of {turn}", flat.volume());
}

/// A thread down a boss and on into the larger part under it: a crescent
/// hardly wider than a hair is cut from the face the boss stands on.
#[test]
fn a_thread_past_the_foot_of_a_boss() {
    for (r, big, high, pitch, long, gone) in [(2.75, 7.25, 1.0, 0.5, 2.5, 6.1643), (5.0, 7.0, 3.0, 1.0, 5.0, 41.9816)] {
        for lift in [0.0, 24.25] {
            let at = DVec3::Z * lift;
            let s = op(&rod(r, high + 1.0).translate(at - DVec3::Z), &rod(big, 40.0).translate(at - DVec3::Z * 40.0), Op::Join).unwrap();
            let helix = [Edge::helix(r, pitch, long + pitch, -DVec3::Z, DVec3::X).unwrap().translate(at + DVec3::Z * (high + pitch))];
            let c = at + v(r, 0.0, high + pitch);
            let k = [c + v(pitch * 0.1, 0.0, -pitch * 0.46), c - v(pitch * 0.6134, 0.0, 0.0), c + v(pitch * 0.1, 0.0, pitch * 0.46)];
            let tooth: Vec<Edge> = (0..3).map(|i| Edge::line(k[i], k[(i + 1) % 3]).unwrap()).collect();
            let cut = Solid::sweep(&tooth, &helix, ProfileOrient::Up(-DVec3::Z)).unwrap();
            let m = op(&s, &cut, Op::Cut).unwrap();
            assert!(m.is_valid() && (s.volume() - m.volume() - gone).abs() < 2e-3 * gone, "{r} at {lift}: {}", s.volume() - m.volume());
        }
    }
}

#[test]
fn surfaces_made_solid() {
    let plane = Solid::surf_planar(&poly(&[[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 10.0, 0.0], [0.0, 10.0, 0.0]])).unwrap().remove(0);
    let one = |r: Result<Vec<Solid>, Error>| r.map(|mut v| v.remove(0));
    let half = Solid::surf_revolve(&[Edge::line(v(10.0, 0.0, 0.0), v(10.0, 0.0, 15.0)).unwrap()], DVec3::ZERO, DVec3::Z, PI).unwrap().remove(0);
    let both = |t: f64| one(half.thicken(t));
    // Outside or inside: which it is, the side of the surface says.
    let (a, b) = (both(2.0), both(-2.0));
    let grown = a.as_ref().map_or(0.0, Solid::volume) > PI * 150.0 * 2.0;
    let (out, in_) = (PI / 2.0 * 15.0 * 44.0, PI / 2.0 * 15.0 * 36.0);
    let cube = block(10.0, 10.0, 10.0);
    let skins: Vec<Solid> = cube.iter_face().map(|f| cube.surf_offset(&[f.id()], 0.0).unwrap().remove(0)).collect();
    let dome = Solid::surf_revolve(&[Edge::arc_3pts(v(10.0, 0.0, 0.0), v(10.0 * 0.5f64.sqrt(), 0.0, 10.0 * 0.5f64.sqrt()), v(0.0, 0.0, 10.0)).unwrap()], DVec3::ZERO, DVec3::Z, 2.0 * PI);
    let bowl = dome.and_then(|d| { let s = d[0].thicken(1.0)?; let t = d[0].thicken(-1.0)?; Ok(if s[0].volume() < t[0].volume() { s } else { t }.into_iter().next().unwrap()) });
    all(vec![
        Known { name: "sheet made thick", s: one(plane.thicken(1.5)), volume: 300.0, area: 490.0, off: EXACT, inside: &[], outside: &[[-0.1, 5.0, 0.5]] },
        Known { name: "half tube", s: a, volume: if grown { out } else { in_ }, area: 0.0, off: EXACT, inside: &[], outside: &[[0.0, -10.0, 5.0], [0.0, 0.0, 5.0]] },
        Known { name: "half tube, inward", s: b, volume: if grown { in_ } else { out }, area: 0.0, off: EXACT, inside: &[], outside: &[[0.0, -10.0, 5.0], [0.0, 0.0, 5.0]] },
        Known { name: "bowl", s: bowl, volume: 2.0 / 3.0 * PI * (1000.0 - 729.0), area: 0.0, off: 1e-7, inside: &[[0.0, 0.0, 9.5]], outside: &[[0.0, 0.0, 8.9], [0.0, 0.0, 10.1]] },
        Known { name: "box of six sheets", s: one(Solid::surf_knit(&skins, 1e-4)), volume: 1000.0, area: 600.0, off: EXACT, inside: &[[5.0, 5.0, 5.0]], outside: &[[5.0, 5.0, 10.1]] },
    ]);
}

/// Which way the axis of a round face points means something: the mates of an
/// assembly keep what is aligned by it, also those in files made with
/// OpenCASCADE. It is as there.
#[test]
fn axes_point_as_in_opencascade() {
    let z = |s: &Solid, r: f64| -> Vec<f64> {
        s.iter_face()
            .filter_map(|f| f.surface())
            .filter(|s| matches!(s.kind, SurfaceKind::Cylinder { radius } | SurfaceKind::Cone { radius, .. } if (radius - r).abs() < 1e-9))
            .map(|s| s.axis_z.z.round())
            .collect()
    };
    // Extruded: back to the sketch, whichever way its circle goes round.
    for way in [1.0, -1.0] {
        let c = Edge::circle(5.0, DVec3::Z * way).unwrap();
        for up in [1.0, -1.0] {
            assert_eq!(z(&Solid::extrude([&c], DVec3::Z * 20.0 * up).unwrap(), 5.0), [-up]);
        }
    }
    // Revolved: as the line of the sketch was drawn, whatever the axis.
    let p = [v(2.0, 0.0, 0.0), v(6.0, 0.0, 0.0), v(6.0, 0.0, 9.0), v(2.0, 0.0, 9.0)];
    let l: Vec<Edge> = (0..4).map(|i| Edge::line(p[i], p[(i + 1) % 4]).unwrap()).collect();
    for axis in [1.0, -1.0] {
        let s = Solid::revolve(&l, DVec3::ZERO, DVec3::Z * axis, 2.0 * PI).unwrap();
        assert_eq!((z(&s, 6.0), z(&s, 2.0)), (vec![1.0], vec![-1.0]));
    }
    // A chamfered rim: to the end of the shaft.
    let s = Solid::extrude([&Edge::circle(5.0, DVec3::Z).unwrap()], DVec3::Z * 20.0).unwrap();
    let rims: Vec<&Edge> = s.iter_edge().filter(|e| (e.start_point() - e.end_point()).length() < 1e-9).collect();
    let s = s.chamfer_edges(1.0, rims).unwrap();
    let mut cones: Vec<(f64, f64)> = s.iter_face().filter_map(|f| f.surface()).filter(|s| matches!(s.kind, SurfaceKind::Cone { .. })).map(|s| (s.origin.z.round(), s.axis_z.z.round())).collect();
    cones.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(cones, [(1.0, -1.0), (19.0, 1.0)]);
}

/// Two equal holes that cross right at the face of a plate: both leave it
/// through one and the same ellipse. What both take is counted once: half of
/// 16/3 r³ / sin, with the angle between them.
#[test]
fn two_holes_out_of_one_mouth() {
    let (r, high) = (1.6, 6.0);
    let plate = Solid::cube(v(-12.0, -22.0, 0.0), v(12.0, 22.0, high));
    for lean in [20.0_f64, 45.0, 54.0, 65.0] {
        for turn in [0.0_f64, 37.0, 90.0] {
            let a = lean.to_radians();
            let hole = |s: f64| rod(r, 80.0).translate(DVec3::Z * -40.0).rotate(DVec3::ZERO, DVec3::Z, turn.to_radians()).rotate(DVec3::ZERO, DVec3::X, a * s);
            let m = cut(&cut(&plate, &hole(1.0)).unwrap(), &hole(-1.0)).unwrap();
            let gone = 2.0 * PI * r * r * high / a.cos() - 8.0 / 3.0 * r.powi(3) / (2.0 * a).sin();
            assert!(m.is_valid() && (plate.volume() - m.volume() - gone).abs() < 1e-5 * gone, "{lean} {turn}: {}", plate.volume() - m.volume());
        }
    }
}
