//! Issue #73: areas of a sketch that lie side by side make one body, without
//! an edge where they meet.
use mendy_document::sketch::*;
use mendy_document::*;
use mendy_kernel::*;

fn rect(s: &mut Sketch, x0: f64, y0: f64, x1: f64, y1: f64) {
    let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| s.add_point(DVec2::new(x, y)));
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
}
fn line(s: &mut Sketch, a: (f64, f64), b: (f64, f64)) {
    let (a, b) = (s.add_point(DVec2::new(a.0, a.1)), s.add_point(DVec2::new(b.0, b.1)));
    s.add_line(a, b, false);
}
fn circle(s: &mut Sketch, x: f64, y: f64, r: f64) {
    let c = s.add_point(DVec2::new(x, y));
    s.add_entity(EntityKind::Circle { center: c, radius: r }, false);
}
fn arc(s: &mut Sketch, c: (f64, f64), a: (f64, f64), b: (f64, f64)) {
    let [center, start, end] = [c, a, b].map(|p| s.add_point(DVec2::new(p.0, p.1)));
    s.add_entity(EntityKind::Arc { center, start, end }, false);
}

/// Bodies, faces and edges, and the edges of the yellow preview of the last
/// feature.
type Made = (usize, usize, usize, usize);

fn made(s: Sketch, picks: &[[f64; 2]], each: bool, params: &ExtrudeParams) -> Result<Made, String> {
    let mut d = Document::new("t");
    let sk = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    let sets: Vec<Vec<[f64; 2]>> = if each { picks.iter().map(|p| vec![*p]).collect() } else { vec![picks.to_vec()] };
    let mut last = sk;
    for contours in sets {
        last = d.add_feature(FeatureKind::Extrude { sketch: sk, cut: false, params: ExtrudeParams { contours, ..params.clone() } });
    }
    built(&d, last)
}

fn built(d: &Document, last: FeatureId) -> Result<Made, String> {
    let mut k = Kernel::new();
    let o = k.rebuild(d, None);
    if !o.errors.is_empty() {
        return Err(format!("{:?}", o.errors));
    }
    Ok((o.solid_count, o.faces.len(), o.edges.len(), k.tool_lines(last).len()))
}

#[test]
fn areas_side_by_side_are_one_body() {
    let mut cases: Vec<(&str, Sketch, Vec<[f64; 2]>, (usize, usize, usize))> = vec![];
    let mut add = |name, draw: &dyn Fn(&mut Sketch), picks: &[[f64; 2]], want| {
        let mut s = Sketch::new();
        draw(&mut s);
        cases.push((name, s, picks.to_vec(), want));
    };
    let block = (1, 6, 12);
    add("line across", &|s| { rect(s, 0., 0., 40., 20.); line(s, (15., 0.), (15., 20.)) }, &[[5., 5.], [30., 5.]], block);
    add("cross", &|s| { rect(s, 0., 0., 40., 20.); line(s, (15., 0.), (15., 20.)); line(s, (0., 8.), (40., 8.)) }, &[[5., 5.], [30., 5.], [5., 15.], [30., 15.]], block);
    add("slanted", &|s| { rect(s, 0., 0., 40., 20.); line(s, (11.3, 0.), (27.7, 20.)) }, &[[2., 5.], [38., 5.]], block);
    add("arc across", &|s| { rect(s, 0., 0., 40., 20.); arc(s, (0., 0.), (15., 0.), (0., 15.)) }, &[[2., 2.], [38., 5.]], block);
    add("circle in it", &|s| { rect(s, 0., 0., 40., 20.); circle(s, 20., 10., 5.) }, &[[2., 2.], [20., 10.]], block);
    add("two rectangles", &|s| { rect(s, 0., 0., 15., 20.); rect(s, 15., 0., 40., 20.) }, &[[5., 5.], [30., 5.]], block);
    add("two rectangles, none picked", &|s| { rect(s, 0., 0., 15., 20.); rect(s, 15., 0., 40., 20.) }, &[], block);
    add("a step", &|s| { rect(s, 0., 0., 15., 20.); rect(s, 15., 0., 40., 12.) }, &[[5., 5.], [30., 5.]], (1, 8, 18));
    add("three in a row, none picked", &|s| { rect(s, 0., 0., 10., 20.); rect(s, 10., 0., 25., 20.); rect(s, 25., 0., 40., 20.) }, &[], block);
    add("line across, none picked", &|s| { rect(s, 0., 0., 40., 20.); line(s, (15., 0.), (15., 20.)) }, &[], block);
    add("circles", &|s| { circle(s, 0., 0., 10.); circle(s, 12., 0., 10.) }, &[[-5., 0.], [6., 0.], [17., 0.]], (1, 4, 6));
    add("ring and disc", &|s| { circle(s, 0., 0., 10.); circle(s, 0., 0., 4.) }, &[[7., 0.], [0., 0.]], (1, 3, 2));
    let mut bad = vec![];
    for (name, s, picks, want) in cases {
        let plain = ExtrudeParams::default();
        let ways = [
            ("merged", false, plain.clone()),
            ("each its own feature", true, plain.clone()),
            ("Merge result off", false, ExtrudeParams { merge: false, ..plain.clone() }),
            ("two directions, Merge result off", false, ExtrudeParams { merge: false, dir2: Some((EndCondition::Blind, 7.0)), ..plain }),
        ];
        for (way, each, params) in ways {
            if each && picks.is_empty() {
                continue;
            }
            let got = made(s.clone(), &picks, each, &params);
            // The preview of one of several features is that one alone; that
            // of a whole cylinder may have the line where its side closes.
            let right = got.as_ref().is_ok_and(|g| (g.0, g.1, g.2) == want && (each || g.3 == want.2 || name == "ring and disc" && g.3 == 3));
            println!("{name}, {way}: {got:?}, expected {want:?}");
            if !right {
                bad.push(format!("{name}, {way}: {got:?}, expected {want:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Turned about a line: the same.
#[test]
fn areas_side_by_side_are_turned_as_one() {
    let mut s = Sketch::new();
    rect(&mut s, 10., 0., 20., 15.);
    rect(&mut s, 20., 0., 30., 15.);
    let (a, b) = (s.add_point(DVec2::ZERO), s.add_point(DVec2::new(0.0, 10.0)));
    let axis = s.add_line(a, b, true);
    for separate in [false, true] {
        let mut d = Document::new("t");
        let sk = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s.clone() });
        let id = d.add_feature(FeatureKind::Revolve { sketch: sk, cut: false, angle_deg: 120.0, axis: Some(axis), reverse: false, mid_plane: false, edge_axis: None, more: Default::default() });
        d.get_mut(id).unwrap().scope.separate = separate;
        assert_eq!(built(&d, id), Ok((1, 6, 12, 12)), "separate {separate}");
    }
}

/// Contours that share part of a side: which of them, has to be said.
#[test]
fn contours_that_share_part_of_a_side_are_to_be_picked() {
    let mut s = Sketch::new();
    rect(&mut s, 0., 0., 15., 20.);
    rect(&mut s, 15., 0., 40., 12.);
    let e = made(s, &[], false, &ExtrudeParams::default()).unwrap_err();
    assert!(e.contains("Selected Contours"), "{e}");
}
