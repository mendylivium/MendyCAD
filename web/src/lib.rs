//! Parts rebuilt in the browser and compared with volumes worked out by hand.

use mendy_document::sketch::Sketch;
use mendy_document::*;
use mendy_kernel::{BuildOutput, Kernel};

const FLANGE: &str = include_str!("../../examples/flange.mendy");

/// With OpenCASCADE: keep cadrum's stand-ins for the system calls that a
/// browser does not have. They only have to be reachable.
pub fn link_kernel() {
    #[cfg(feature = "occt")]
    cadrum::__anchor_wasi_stub();
}

fn rebuild(doc: &Document) -> Result<BuildOutput, String> {
    let out = Kernel::new().rebuild(doc, None);
    match out.errors.values().next() {
        Some(e) => Err(e.clone()),
        None => Ok(out),
    }
}

fn near(what: &str, got: f64, want: f64) -> Result<String, String> {
    if (got - want).abs() <= want * 1e-4 { Ok(format!("{what}: {got:.2} mm3")) } else { Err(format!("{what}: {got:.2}, expected {want:.2} mm3")) }
}

/// 40 x 20 x 10 block with one edge rounded.
fn block(radius: f64) -> Document {
    let mut d = Document::new("block");
    let mut s = Sketch::new();
    let p = [(-20., -10.), (20., -10.), (20., 10.), (-20., 10.)].map(|(x, y)| s.add_point(DVec2::new(x, y)));
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let sketch = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch, cut: false, params: Default::default() });
    let edge = EdgeRef { mid: DVec3::new(0., 10., 10.), a: DVec3::new(-20., 10., 10.), b: DVec3::new(20., 10., 10.) };
    d.add_feature(FeatureKind::Fillet { radius, edges: vec![edge], faces: vec![], more: Default::default() });
    d
}

fn fillet() -> Result<String, String> {
    near("Box + fillet", rebuild(&block(2.))?.volume, 8000. - (4. - std::f64::consts::PI) * 40.)
}

/// A shape that cannot be made must come back as an error: nothing can be
/// caught here.
fn refused() -> Result<String, String> {
    match rebuild(&block(500.)) {
        Err(_) => Ok("Impossible fillet: refused".into()),
        Ok(_) => Err("A 500 mm fillet was accepted".into()),
    }
}

fn flange() -> Result<(BuildOutput, String), String> {
    let out = rebuild(&Document::from_json(FLANGE)?)?;
    let pi = std::f64::consts::PI;
    let want = pi * (55. * 55. * 12. + 24. * 24. * 30. - 14. * 14. * 42. - 6. * 25. * 12.);
    let line = near("Flange", out.volume, want)?;
    let line = format!("{line}, {} faces, {} triangles", out.faces.len(), out.mesh.tri_face.len());
    Ok((out, line))
}

/// A steel bar held at one end and pushed down at the other, against the
/// books: F L3 / (3 E I), and a little for the shear.
fn simulation() -> Result<String, String> {
    use mendy_fea::*;
    let d = block(2.);
    let out = rebuild(&Document { features: d.features[..2].to_vec(), ..d })?;
    let p = |i: u32| { let p = out.mesh.positions[i as usize]; DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64) };
    let mut s = Shape::default();
    for (t, f) in out.mesh.indices.chunks_exact(3).zip(&out.mesh.tri_face) {
        s.triangles.push([p(t[0]), p(t[1]), p(t[2])]);
        s.face.push(*f as u32);
    }
    for (i, e) in out.edges.iter().enumerate() {
        s.edges.push((e.points.clone(), out.faces.iter().enumerate().filter(|f| f.1.edges.contains(&i)).map(|f| f.0 as u32).collect()));
    }
    let end = |x: f64| out.faces.iter().position(|f| (f.center.x - x).abs() < 1e-3).map(|f| (0, f as u32)).ok_or("no such face");
    let steel = Material { e: 210_000., nu: 0.28, density: 7.8e-9, expansion: 1.3e-5, conductivity: 43., heat: 4.4e8 };
    let m = Model {
        bodies: vec![(divide(s, Fineness::usual(8000., 2800., 1.), 60_000, &|| false)?, Some(steel))],
        holds: vec![Hold { faces: vec![end(-20.)?], frame: Frame::Space(Default::default()), to: [Some(0.); 3] }],
        loads: vec![Load::Force(vec![end(20.)?], DVec3::new(0., 0., -1000.))],
        ..Default::default()
    };
    let a = mendy_fea::steady(&m, &|_, _| false)?;
    let far = a.moves[0].iter().map(|u| -u.z).fold(0., f64::max);
    let want = 1000. * 40f64.powi(3) / (3. * 210_000. * 20. * 1000. / 12.) + 1.2 * 1000. * 40. / (82_031. * 200.);
    if (far / want - 1.).abs() < 0.06 { Ok(format!("Simulation: bends {far:.5} mm, by hand {want:.5}")) } else { Err(format!("Simulation: bends {far:.5} mm, not {want:.5}")) }
}

/// Did everything pass, what happened, and the flange. With every kernel in
/// the program, the one used unless the options say otherwise last.
pub fn check() -> (bool, String, BuildOutput) {
    use mendy_kernel::Engine;
    let mut model = BuildOutput::default();
    let mut report = vec![];
    let engines: &[Engine] = if mendy_kernel::has_choice() { &[Engine::Mendy, Engine::OpenCascade] } else { &[mendy_kernel::engine()] };
    for e in engines {
        mendy_kernel::set_engine(*e);
        let name = match mendy_kernel::engine() {
            Engine::OpenCascade => "OpenCASCADE",
            Engine::Mendy => "mendy-brep",
        };
        report.extend([fillet(), refused(), flange().map(|(out, line)| {
            model = out;
            line
        }), simulation()].map(|r| (name, r)));
    }
    let ok = report.iter().all(|r| r.1.is_ok());
    let mut text = String::from(if ok { "Mendy CAD kernel test: PASSED" } else { "Mendy CAD kernel test: FAILED" });
    for (name, r) in report {
        text += &match r {
            Ok(s) => format!("\nOK    {name}: {s}"),
            Err(s) => format!("\nFAIL  {name}: {s}"),
        };
    }
    (ok, text, model)
}
