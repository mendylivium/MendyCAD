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
        })].map(|r| (name, r)));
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
