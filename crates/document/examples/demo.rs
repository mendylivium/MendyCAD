//! Writes a small demo part (`demo.mendy`): a dimensioned plate on the Top
//! plane, a through-all cut sketched on its top face, and a fillet-free edge
//! set for testing. Usage: `cargo run -p mendy-document --example demo -- out.mendy`
use mendy_document::sketch::*;
use mendy_document::*;

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "demo.mendy".into());
    let mut doc = Document::new("Demo");

    // Plate: center rectangle 100 x 60 on Top plane.
    let mut s = Sketch::new();
    let c = [(-50.0, -30.0), (50.0, -30.0), (50.0, 30.0), (-50.0, 30.0)].map(|(x, y)| s.add_point(DVec2::new(x, y)));
    let mut l = [0; 4];
    for i in 0..4 {
        l[i] = s.add_line(c[i], c[(i + 1) % 4], false);
    }
    s.add_constraint(Constraint::Horizontal(l[0]), DVec2::ZERO);
    s.add_constraint(Constraint::Horizontal(l[2]), DVec2::ZERO);
    s.add_constraint(Constraint::Vertical(l[1]), DVec2::ZERO);
    s.add_constraint(Constraint::Vertical(l[3]), DVec2::ZERO);
    let d1 = s.add_line(c[0], c[2], true);
    s.add_constraint(Constraint::Midpoint(ORIGIN, d1), DVec2::ZERO);
    s.add_constraint(Constraint::Distance { a: c[0], b: c[1], value: 100.0, orient: DistOrient::Aligned }, DVec2::new(0.0, -42.0));
    s.add_constraint(Constraint::Distance { a: c[1], b: c[2], value: 60.0, orient: DistOrient::Aligned }, DVec2::new(62.0, 0.0));
    s.solve();
    println!("plate sketch: {:?}, dof {}", s.state(), s.report.dof);
    let s1 = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: s });
    doc.add_feature(FeatureKind::Extrude { sketch: s1, cut: false, params: ExtrudeParams { depth: 12.0, ..Default::default() } });

    // Slot-ish cut: circle on the top face.
    let mut s = Sketch::new();
    let cc = s.add_point(DVec2::new(20.0, 0.0));
    let e = s.add_entity(EntityKind::Circle { center: cc, radius: 8.0 }, false);
    s.add_constraint(Constraint::Diameter { e, value: 16.0 }, DVec2::new(32.0, 12.0));
    s.add_constraint(Constraint::HorizontalPoints(cc, ORIGIN), DVec2::ZERO);
    s.add_constraint(Constraint::Distance { a: ORIGIN, b: cc, value: 25.0, orient: DistOrient::Horizontal }, DVec2::new(12.0, -14.0));
    s.solve();
    println!("cut sketch: {:?}", s.state());
    let top = FaceRef { point: DVec3::new(0.0, 12.0, 0.0), normal: DVec3::Y, radius: 0.0 };
    let s2 = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top), sketch: s });
    doc.add_feature(FeatureKind::Extrude { sketch: s2, cut: true, params: ExtrudeParams { end: EndCondition::ThroughAll, ..Default::default() } });

    // Boss on the top face: a 30x30 block.
    let mut s = Sketch::new();
    let c = [(-40.0, -20.0), (-10.0, -20.0), (-10.0, 10.0), (-40.0, 10.0)].map(|(x, y)| s.add_point(DVec2::new(x, y)));
    for i in 0..4 {
        s.add_line(c[i], c[(i + 1) % 4], false);
    }
    s.solve();
    let s3 = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top), sketch: s });
    let boss = doc.add_feature(FeatureKind::Extrude { sketch: s3, cut: false, params: ExtrudeParams { depth: 20.0, ..Default::default() } });
    doc.add_feature(FeatureKind::Mirror { features: vec![boss], plane: PlaneRef::Std(StdPlane::Front), alone: false, bodies: vec![], more: Default::default() });
    std::fs::write(&out, doc.to_json()).unwrap();
    println!("wrote {out}");
}
