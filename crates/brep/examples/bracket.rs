//! A bracket from start to file: an angle with a round inner corner, two
//! holes and bevelled top edges, written as bracket.step and bracket.stl.
use mendy_brep::{DVec3, Edge, Error, Solid, Tessellation};

fn main() -> Result<(), Error> {
    let p = |x: f64, z: f64| DVec3::new(x, 0.0, z);
    let outline = Edge::polygon(&[p(0.0, 0.0), p(60.0, 0.0), p(60.0, 6.0), p(6.0, 6.0), p(6.0, 40.0), p(0.0, 40.0)])?;
    let angle = Solid::extrude(&outline, DVec3::Y * 30.0)?;

    // The edge inside the corner, found by where it is.
    let inside = angle.iter_edge().filter(|e| [e.start_point(), e.end_point()].iter().all(|p| (p.x - 6.0).abs() < 1e-9 && (p.z - 6.0).abs() < 1e-9));
    let mut part = angle.fillet_edges(5.0, inside)?;

    for x in [25.0, 48.0] {
        part = (part - Solid::cylinder(4.0, DVec3::Z * 10.0).translate(DVec3::new(x, 15.0, -2.0))).build()?;
    }
    let top = part.iter_edge().filter(|e| e.length() > 10.0 && e.start_point().z > 39.9 && e.end_point().z > 39.9);
    let part = part.chamfer_edges(1.0, top)?;

    let (volume, center) = part.volume_and_center();
    println!("{} faces, {volume:.3} mm3, center {center:.3}, sound: {}", part.iter_face().count(), part.is_valid());
    Solid::write_step([&part], &mut std::fs::File::create("bracket.step")?)?;
    Solid::mesh([&part], Tessellation::default())?.write_stl(&mut std::fs::File::create("bracket.stl")?)
}
