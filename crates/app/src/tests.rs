//! Drives the real tool systems with synthetic mouse and keyboard input.
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use mendy_document::sketch::*;
use mendy_document::*;
use std::f64::consts::PI;

use crate::commands::{self, KernelRes};
use crate::sketch_mode::{self, ClickTimer, DimLabels, SnapViz};
use crate::state::*;
use crate::ui::{UiLayout, set_tool};
use crate::view::ViewInfo;

struct Rig(World);
impl Rig {
    fn new() -> Self {
        let mut w = World::new();
        w.insert_resource(Cad::default());
        w.insert_resource(UiLayout::default());
        w.init_resource::<ButtonInput<MouseButton>>();
        w.init_resource::<ButtonInput<KeyCode>>();
        w.init_resource::<DimLabels>();
        w.init_resource::<SnapViz>();
        w.init_resource::<ClickTimer>();
        w.init_resource::<Time>();
        w.insert_resource(ViewInfo { target: Vec3::ZERO, rot: Quat::IDENTITY, scale: 0.1, eye: None, viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true, reach: 1.0 });
        w.insert_non_send(KernelRes::new());
        Rig(w)
    }
    fn cad(&mut self) -> &mut Cad { self.0.resource_mut::<Cad>().into_inner() }
    fn look(&mut self, rot: Quat) { self.0.resource_mut::<ViewInfo>().rot = rot; }
    /// One frame, and the frames after it until a build or a preview on
    /// the thread is done (most tests look at the outcome).
    fn step(&mut self) {
        self.step_once();
        let mut n = 0;
        while self.cad().lent && n < 20_000 {
            std::thread::sleep(std::time::Duration::from_millis(1));
            self.step_once();
            n += 1;
        }
    }
    fn step_once(&mut self) {
        self.0.run_system_once(sketch_mode::sketch_input).unwrap();
        self.0.run_system_once(crate::part_mode::part_input).unwrap();
        self.0.run_system_once(commands::rebuild_system).unwrap();
        self.0.resource_mut::<ButtonInput<MouseButton>>().clear();
        self.0.resource_mut::<ButtonInput<KeyCode>>().clear();
    }
    fn at(&mut self, p: DVec3) {
        let s = self.0.resource::<ViewInfo>().to_screen_d(p);
        self.0.resource_mut::<ViewInfo>().cursor = Some(s);
    }
    fn click(&mut self, x: f64, y: f64, z: f64) {
        self.0.resource_mut::<Time>().advance_by(std::time::Duration::from_secs(1));
        self.at(DVec3::new(x, y, z));
        self.step();
        self.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        self.step();
        self.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
        self.step();
    }
    fn drag(&mut self, a: DVec3, b: DVec3) {
        self.0.resource_mut::<Time>().advance_by(std::time::Duration::from_secs(1));
        self.at(a); self.step();
        self.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        self.step();
        self.at(b); self.step();
        self.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
        self.step();
    }
    fn key(&mut self, k: KeyCode) {
        let mut i = self.0.resource_mut::<ButtonInput<KeyCode>>();
        i.press(k);
        self.step();
        let mut i = self.0.resource_mut::<ButtonInput<KeyCode>>();
        i.release(k);
        i.clear();
    }
    fn tool(&mut self, t: SketchTool) { set_tool(self.cad(), SketchTool::Select); set_tool(self.cad(), t); }
    fn front_sketch(&mut self) { commands::start_sketch(self.cad(), PlaneRef::Std(StdPlane::Front), AfterSketch::None); self.step(); self.tool(SketchTool::Select); }
    fn lines(&mut self) -> usize { self.cad().active_sketch().unwrap().live_entities().count() }
    fn block(&mut self) {
        self.front_sketch();
        self.tool(SketchTool::CenterRect);
        self.click(0., 0., 0.);
        self.click(18., 9., 0.);
        for ((x, y), (lx, ly), v) in [((0., 9.), (0., 16.), 40.), ((20., 0.), (26., 0.), 20.)] {
            self.tool(SketchTool::SmartDim);
            // Click beside the midpoint: the edge itself, not a vertex.
            let (dx, dy) = if x == 0. { (4., 0.) } else { (0., 4.) };
            self.click(x + dx, y + dy, 0.);
            self.click(lx, ly, 0.);
            let c = self.cad().sketch.as_ref().unwrap().modify.clone().expect("Modify box").0;
            assert!(sketch_mode::apply_modify(self.cad(), c, v));
            self.cad().sketch.as_mut().unwrap().modify = None;
        }
        assert_eq!(self.cad().active_sketch().unwrap().state(), DefinitionState::FullyDefined);
        commands::start_command(self.cad(), CadCmd::ExtrudeBoss);
        self.step();
        assert!(self.cad().preview_tool.is_some(), "no yellow preview");
        commands::commit_pm(self.cad());
        self.step();
        self.vol(8000.);
    }
    #[track_caller]
    fn vol(&mut self, want: f64) {
        let o = &self.cad().out;
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert!((o.volume - want).abs() < 0.01, "volume {} expected {want}", o.volume);
    }
}

#[test] fn rectangle_dimension_extrude() { Rig::new().block(); }

#[test] fn sketch_on_face_then_cut_and_undo() {
    let mut r = Rig::new();
    r.block();
    r.click(5., 3., 10.);
    assert!(matches!(r.cad().selection[..], [Sel::Face(_)]), "{:?}", r.cad().selection);
    crate::ui::sketch_button(r.cad());
    r.step();
    r.tool(SketchTool::Circle);
    r.click(0., 0., 10.);
    r.click(3., 0.5, 10.);
    let e = r.cad().active_sketch().unwrap().live_entities().next().unwrap().0;
    let rad = r.cad().active_sketch().unwrap().radius(e).unwrap();
    commands::start_command(r.cad(), CadCmd::ExtrudeCut);
    if let FeatureKind::Extrude { params, .. } = &mut r.cad().pm.as_mut().unwrap().draft { params.end = EndCondition::ThroughAll; }
    r.step();
    commands::commit_pm(r.cad());
    r.step();
    r.vol(8000. - PI * rad * rad * 10.);
    r.cad().undo();
    r.step();
    r.vol(8000.);
    r.cad().redo();
    r.step();
    r.vol(8000. - PI * rad * rad * 10.);
}

#[test] fn fillet_two_edges_by_clicking() {
    let mut r = Rig::new();
    r.block();
    commands::start_command(r.cad(), CadCmd::Fillet);
    r.step();
    r.click(5., 10., 10.);
    r.click(5., -10., 10.);
    commands::commit_pm(r.cad());
    r.step();
    r.vol(8000. - 2. * (4. - PI) * 40.);
}

#[test] fn line_chain_closes_and_extrudes() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Line);
    for (x, y) in [(0., 0.), (20., 0.), (20., 10.), (0., 0.)] { r.click(x, y, 0.); }
    assert_eq!(r.lines(), 3);
    assert!(r.cad().sketch.as_ref().unwrap().ts.clicks.is_empty(), "chain should end when closed");
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    r.step();
    commands::commit_pm(r.cad());
    r.step();
    r.vol(1000.);
}

#[test] fn escape_leaves_no_ghost_point() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Line);
    r.click(7., 7., 0.);
    r.key(KeyCode::Escape);
    r.step();
    assert!(!r.cad().active_sketch().unwrap().live_orphans());
}

#[test] fn plane_pick_flow_from_extrude() {
    let mut r = Rig::new();
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    r.step();
    r.click(10., 10., 0.);
    assert!(r.cad().sketch.is_some(), "clicking a plane should open a sketch");
    r.tool(SketchTool::CornerRect);
    r.click(0., 0., 0.);
    r.click(10., 10., 0.);
    commands::exit_sketch(r.cad(), true);
    r.step();
    assert!(r.cad().pm.is_some(), "Extrude should resume");
    commands::commit_pm(r.cad());
    r.step();
    r.vol(1000.);
}

#[test] fn arc_tool_and_trim() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Arc);
    r.click(0., 0., 0.);
    r.click(10., 0., 0.);
    for a in 1..=9 { let a = a as f64 * 0.1 * PI; r.at(DVec3::new(10. * a.cos(), 10. * a.sin(), 0.)); r.step(); }
    r.click(-10., 0., 0.);
    assert_eq!(r.lines(), 1);
    let sk = r.cad().active_sketch().unwrap();
    assert!(sk.distance_to_entity(0, DVec2::new(0., 10.)) < 0.1 && sk.distance_to_entity(0, DVec2::new(0., -10.)) > 5.);
    r.tool(SketchTool::Line);
    r.click(0., -5., 0.);
    r.click(0., 20., 0.);
    r.key(KeyCode::Escape);
    r.tool(SketchTool::Trim);
    r.click(0., 16., 0.);
    let sk = r.cad().active_sketch().unwrap();
    assert!(sk.distance_to_entity(1, DVec2::new(0., 16.)) > 5., "upper stub should be gone");
}

#[test] fn drag_moves_free_point_but_not_defined_one() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Line);
    r.click(0., 0., 0.);
    r.click(20., 7., 0.);
    r.key(KeyCode::Escape);
    r.tool(SketchTool::Select);
    r.drag(DVec3::new(20., 7., 0.), DVec3::new(25., 12., 0.));
    let (_, b) = r.cad().active_sketch().unwrap().line_points(0).unwrap();
    let p = r.cad().active_sketch().unwrap().p(b);
    assert!(p.distance(DVec2::new(25., 12.)) < 0.2, "{p}");
    let o = r.cad().active_sketch().unwrap().p(ORIGIN);
    assert_eq!(o, DVec2::ZERO);
}

#[test] fn over_defining_dimension_becomes_driven() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Circle);
    r.click(5., 5., 0.);
    r.click(10., 5.5, 0.);
    for _ in 0..2 {
        r.tool(SketchTool::SmartDim);
        r.click(5., 10.02, 0.);
        r.click(15., 15., 0.);
        r.cad().sketch.as_mut().unwrap().modify = None;
    }
    let dims: Vec<bool> = r.sk().live_constraints().filter(|c| c.1.kind.is_dimension()).map(|c| c.1.driven).collect();
    assert_eq!(dims, [false, true]);
    assert_ne!(r.sk().state(), DefinitionState::OverDefined);
}

#[test] fn hole_wizard_flow() {
    let mut r = Rig::new();
    r.block();
    commands::start_command(r.cad(), CadCmd::HoleWizard);
    r.step();
    // The Type tab comes first: a click on the model picks nothing yet.
    assert_eq!(r.cad().pm.as_ref().unwrap().focus, PmFocus::Idle);
    r.cad().pm.as_mut().unwrap().focus = PmFocus::HoleFace;
    r.click(5., 3., 10.);
    assert!(r.cad().sketch.is_some());
    r.click(8., 4., 10.);
    commands::exit_sketch(r.cad(), true);
    r.step();
    r.vol(8000. - PI * 3.3 * 3.3 * 10.);
}

#[test] fn hole_wizard_inch_sizes() {
    let mut p = HoleParams { size: "1/4".into(), ..HoleParams::default() };
    p.apply_size();
    assert!(p.inch && (p.diameter - 0.266 * 25.4).abs() < 1e-3 && p.csk_angle_deg == 82.0, "{p:?}");
    assert!((p.cbore_diameter - 0.4375 * 25.4).abs() < 1e-3 && (p.cbore_depth - 6.35).abs() < 1e-3);
    p.tapped = true;
    p.apply_size();
    assert!((p.diameter - 0.201 * 25.4).abs() < 1e-3);
    assert_eq!(p.thread().unwrap().0, "1/4-20 UNC - 2B");
    assert!((p.nominal().unwrap() - 6.35).abs() < 1e-9);
    p.size = "#10".into();
    assert!((p.nominal().unwrap() - 0.19 * 25.4).abs() < 1e-9);
    p.size = "1".into();
    assert!((p.nominal().unwrap() - 25.4).abs() < 1e-9);
    p.size = "M6".into();
    p.apply_size();
    assert!(!p.inch && (p.diameter - 5.0).abs() < 1e-9);
}

/// Sizes typed into the on-screen boxes while drawing: the entity is made
/// that size where the cursor points, with a dimension for each.
#[test] fn numeric_input_sizes_and_dimensions() {
    fn typed(r: &mut Rig, a: &str, b: Option<&str>) {
        let ts = &mut r.cad().sketch.as_mut().unwrap().ts;
        ts.typed = [Some(a.into()), b.map(Into::into)];
        ts.typed_enter = true;
        r.step();
    }
    fn dims(r: &mut Rig) -> Vec<f64> {
        let mut v: Vec<f64> = r.sk().constraints.iter().filter(|c| !c.driven).filter_map(|c| match c.kind { Constraint::Distance { value, .. } | Constraint::Diameter { value, .. } => Some(value), _ => None }).collect();
        v.sort_by(f64::total_cmp);
        v
    }
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Line);
    r.click(0., 0., 0.);
    r.at(DVec3::new(7., 7., 0.));
    r.step();
    typed(&mut r, "25", None);
    let end = DVec2::splat(25.0 / 2f64.sqrt());
    assert!(r.sk().points.iter().any(|p| p.pos.distance(end) < 1e-6), "the line ends 25 away along the cursor");
    assert_eq!(dims(&mut r), vec![25.0]);
    // The chain goes on from there; an angle of 90 stands it up.
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.clicks.len(), 1);
    r.at(DVec3::new(3., 30., 0.));
    r.step();
    typed(&mut r, "10", Some("90"));
    assert!(r.sk().points.iter().any(|p| p.pos.distance(end + DVec2::new(0.0, 10.0)) < 1e-6));
    assert!(r.sk().constraints.iter().any(|c| matches!(c.kind, Constraint::Vertical(_))));
    assert_eq!(dims(&mut r), vec![10.0, 25.0]);

    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Circle);
    r.click(0., 0., 0.);
    r.at(DVec3::new(3., 1., 0.));
    r.step();
    typed(&mut r, "20", None);
    let sk = r.sk();
    let c = sk.live_entities().find(|(_, e)| matches!(e.kind, EntityKind::Circle { .. })).map(|x| x.0).expect("a circle");
    assert!((sk.radius(c).unwrap() - 10.0).abs() < 1e-9);
    assert_eq!(dims(&mut r), vec![20.0]);

    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::CornerRect);
    r.click(0., 0., 0.);
    r.at(DVec3::new(5., -3., 0.));
    r.step();
    typed(&mut r, "40", Some("15"));
    assert!(r.sk().points.iter().any(|p| p.pos.distance(DVec2::new(40.0, -15.0)) < 1e-6), "the far corner");
    assert_eq!(dims(&mut r), vec![15.0, 40.0]);
    // Width alone: the height is as drawn, and has no dimension.
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::CenterRect);
    r.click(0., 0., 0.);
    r.at(DVec3::new(5., 4., 0.));
    r.step();
    typed(&mut r, "30", None);
    assert!(r.sk().points.iter().any(|p| p.pos.distance(DVec2::new(15.0, 4.0)) < 1e-6));
    assert_eq!(dims(&mut r), vec![30.0]);
}

#[test] fn pick_works_from_isometric() {
    let mut r = Rig::new();
    r.block();
    r.look(crate::camera::StdView::Isometric.rotation());
    r.click(5., 3., 10.);
    let Some(Sel::Face(f)) = r.cad().selection.first().copied() else { panic!("{:?}", r.cad().selection) };
    assert!(r.cad().out.faces[f].normal.z > 0.99);
}

#[test] fn icons_and_views_look_the_right_way() {
    use crate::camera::StdView::*;
    for (v, d) in [(Front, Vec3::NEG_Z), (Back, Vec3::Z), (Left, Vec3::X), (Right, Vec3::NEG_X), (Top, Vec3::NEG_Y), (Bottom, Vec3::Y)] {
        assert!((v.rotation() * Vec3::NEG_Z).distance(d) < 1e-4, "{v:?}");
    }
}

#[test] fn modify_box_arithmetic() {
    assert_eq!(crate::ui::eval_expr("50/2+5"), Some(30.));
    assert_eq!(crate::ui::eval_expr("(2+3)*4 mm"), Some(20.));
    assert_eq!(crate::ui::eval_expr("abc"), None);
}

// ---- sketch tools ----

impl Rig {
    fn sk(&mut self) -> &Sketch { self.cad().active_sketch().unwrap() }
    fn extrude(&mut self) {
        commands::start_command(self.cad(), CadCmd::ExtrudeBoss);
        self.step();
        commands::commit_pm(self.cad());
        self.step();
    }
    fn sketch_on_top_face(&mut self) {
        self.click(5., 3., 10.);
        crate::ui::sketch_button(self.cad());
        self.step();
    }
}

#[test] fn fillet_tool_corner_and_two_lines() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::CornerRect);
    r.click(0., 0., 0.);
    r.click(30., 20., 0.);
    r.tool(SketchTool::Fillet);
    r.cad().fillet_radius = 4.;
    r.click(30., 20., 0.); // a corner
    r.click(12., 0., 0.); // two lines
    r.click(30., 8., 0.);
    assert_eq!(r.sk().live_entities().filter(|e| matches!(e.1.kind, EntityKind::Arc { .. })).count(), 0, "nothing before OK");
    r.key(KeyCode::Enter);
    assert_eq!(r.sk().live_entities().filter(|e| matches!(e.1.kind, EntityKind::Arc { .. })).count(), 2);
    assert_eq!(r.cad().sketch.as_ref().unwrap().tool, SketchTool::Select);
    // One radius for both, which they follow.
    let radii: Vec<usize> = r.sk().live_constraints().filter(|c| matches!(c.1.kind, Constraint::Radius { .. })).map(|c| c.0).collect();
    assert_eq!(radii.len(), 1);
    assert_eq!(r.sk().live_constraints().filter(|c| matches!(c.1.kind, Constraint::Equal(..))).count(), 1);
    let mut s = r.sk().clone();
    s.constraints[radii[0]].kind.set_display_value(3.);
    s.solve();
    assert!(s.report.bad_constraints.is_empty() && s.report.repeated.is_empty());
    for (e, k) in s.live_entities() {
        assert!(!matches!(k.kind, EntityKind::Arc { .. }) || (s.radius(e).unwrap() - 3.).abs() < 1e-6);
    }
    r.extrude();
    r.vol(10. * (600. - 2. * (4. - PI) * 4.));
}

#[test] fn line_to_arc_with_a_key_draws_slot() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Line);
    r.click(0., 0., 0.);
    r.click(20., 0., 0.);
    r.key(KeyCode::KeyA);
    r.click(20., 10., 0.);
    r.click(0., 10.1, 0.); // snaps tangent/horizontal
    r.at(DVec3::new(-6., 5., 0.));
    r.step();
    r.key(KeyCode::KeyA);
    r.click(0., 0., 0.);
    assert_eq!(r.lines(), 4);
    assert!(r.cad().sketch.as_ref().unwrap().ts.clicks.is_empty());
    assert_ne!(r.sk().state(), DefinitionState::OverDefined);
    r.extrude();
    r.vol(10. * (200. + 25. * PI));
}

#[test] fn line_to_arc_by_returning_to_start() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Line);
    r.click(0., 0., 0.);
    r.click(20., 0., 0.);
    for x in [26., 20.] { r.at(DVec3::new(x, 0., 0.)); r.step(); }
    r.click(20., 10., 0.);
    assert!(r.sk().live_entities().any(|e| matches!(e.1.kind, EntityKind::Arc { .. })));
}

#[test] fn tangent_arc_tool_needs_an_end_point() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::TangentArc);
    r.click(5., 5., 0.);
    assert!(r.cad().sketch.as_ref().unwrap().ts.clicks.is_empty());
    r.tool(SketchTool::Line);
    r.click(0., 0., 0.);
    r.click(20., 0., 0.);
    r.key(KeyCode::Escape);
    r.tool(SketchTool::TangentArc);
    r.click(20., 0., 0.);
    r.click(20., 8., 0.);
    assert_eq!(r.lines(), 2);
}

#[test] fn offset_tool() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::CornerRect);
    r.click(0., 0., 0.);
    r.click(30., 20., 0.);
    r.tool(SketchTool::Offset);
    r.cad().offset_dist = 3.;
    r.click(10., 0., 0.);
    assert_eq!(r.cad().selection.len(), 4);
    r.click(12., 8., 0.);
    assert_eq!(r.lines(), 4, "a click chooses the side, no more");
    r.key(KeyCode::Enter);
    r.extrude();
    r.vol(10. * (600. - 24. * 14.));
}

/// Cap Ends on one side: a line, offset 4 and closed with half circles,
/// extrudes as a slot.
#[test] fn offset_cap_ends_on_one_side() {
    for (arcs, area) in [(true, 20. * 4. + std::f64::consts::PI * 4.), (false, 80.)] {
        let mut r = Rig::new();
        r.front_sketch();
        r.tool(SketchTool::Line);
        r.click(0., 0., 0.);
        r.click(20., 0., 0.);
        r.key(KeyCode::Escape);
        r.tool(SketchTool::Offset);
        r.cad().offset_dist = 4.;
        r.cad().offset_cap = true;
        r.cad().offset_cap_arcs = arcs;
        r.click(10., 0., 0.);
        r.click(10., 3., 0.);
        r.key(KeyCode::Enter);
        r.extrude();
        r.vol(10. * area);
    }
}

#[test] fn offset_of_several_chains_and_single_lines() {
    let mut r = Rig::new();
    r.front_sketch();
    for (a, b) in [(-40., -20.), (10., 30.)] {
        r.tool(SketchTool::CornerRect);
        r.click(a, 5., 0.);
        r.click(b, 25., 0.);
    }
    r.tool(SketchTool::Offset);
    r.cad().offset_dist = 2.;
    r.click(-30., 5., 0.);
    r.click(20., 5., 0.);
    assert_eq!((r.cad().selection.len(), r.lines()), (8, 8));
    // Picked again, one is out; the other goes outwards.
    r.click(-30., 25., 0.);
    assert_eq!(r.cad().selection.len(), 4);
    r.click(-30., 5., 0.);
    // Nothing happens by moving or by waiting.
    r.at(DVec3::new(20., 15., 0.));
    r.step();
    assert_eq!(r.lines(), 8);
    r.key(KeyCode::Enter);
    assert_eq!(r.lines(), 16);
    let (lo, hi) = r.sk().bounds().unwrap();
    assert!(lo.distance(DVec2::new(-42., 3.)) < 0.01 && hi.distance(DVec2::new(32., 27.)) < 0.01, "{lo} {hi}");
    r.cad().undo();
    assert_eq!(r.lines(), 8, "one step");
    // Without the chain: only what is picked. Escape drops it.
    r.tool(SketchTool::Offset);
    r.cad().offset_chain = false;
    r.click(20., 5., 0.);
    assert_eq!(r.cad().selection.len(), 1);
    r.key(KeyCode::Escape);
    assert!(r.cad().selection.is_empty() && r.lines() == 8);
    r.click(20., 5., 0.);
    r.click(20., 25., 0.);
    r.key(KeyCode::Enter);
    assert_eq!(r.lines(), 10);
    // What was selected before is taken along.
    r.cad().selection = vec![Sel::SkEntity(0)];
    set_tool(r.cad(), SketchTool::Offset);
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.offset_picks, vec![0]);
}

#[test] fn mirror_tool() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Centerline);
    r.click(0., -15., 0.);
    r.click(0., 25., 0.);
    r.key(KeyCode::Escape);
    r.tool(SketchTool::Circle);
    r.click(12., 5., 0.);
    r.click(15., 5.2, 0.);
    crate::sketch_mode::mirror_selected(r.cad());
    assert_eq!(r.lines(), 2, "nothing selected: no change");
    r.cad().selection = vec![Sel::SkEntity(1), Sel::SkEntity(0)];
    crate::sketch_mode::mirror_selected(r.cad());
    assert_eq!(r.lines(), 2, "nothing before OK");
    r.key(KeyCode::Enter);
    let rad = r.sk().radius(1).unwrap();
    r.extrude();
    r.vol(20. * PI * rad * rad);
}

/// Offset Entities on a model edge: the edge comes into the sketch as
/// construction geometry that follows the model, and the offset is made
/// from it on the side clicked.
#[test] fn offset_of_a_model_edge() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.cad().offset_dist = 2.0;
    r.tool(SketchTool::Offset);
    // The front edge of the top face (y = -10), away from its middle.
    r.click(5., -10., 10.);
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.offset_edges.len(), 1, "{}", r.cad().status);
    // Beside it, inwards: the side.
    r.click(5., -3., 10.);
    let ts = &r.cad().sketch.as_ref().unwrap().ts;
    assert!(ts.offset_shapes.is_empty() && ts.offset_side.is_some() && ts.offset_edges.len() == 1);
    r.key(KeyCode::Enter);
    let sk = r.sk().clone();
    let f = r.cad().sketch.as_ref().unwrap().frame;
    let w = |p: usize| f.to_world(sk.p(p));
    let line_at = |y: f64, construction: bool| sk.live_entities().any(|(_, e)| e.construction == construction && matches!(e.kind, EntityKind::Line { a, b } if (w(a).y - y).abs() < 1e-6 && (w(b).y - y).abs() < 1e-6 && (w(a).x - w(b).x).abs() > 39.9));
    assert!(line_at(-10., true), "the edge, as construction geometry");
    assert!(line_at(-8., false), "the offset, 2 mm inwards");
}

#[test] fn convert_face_then_extrude_follows_the_model() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.tool(SketchTool::Convert);
    r.click(5., 3., 10.);
    assert_eq!(r.lines(), 0, "nothing before OK");
    r.key(KeyCode::Enter);
    assert_eq!(r.lines(), 4);
    assert_eq!(r.sk().state(), DefinitionState::FullyDefined);
    r.tool(SketchTool::Convert);
    r.click(5., 3., 10.);
    r.key(KeyCode::Enter);
    assert_eq!(r.lines(), 4, "converting twice must not duplicate");
    r.tool(SketchTool::Offset);
    r.click(6., 10., 10.);
    r.click(6., 4., 10.);
    r.key(KeyCode::Enter);
    r.tool(SketchTool::Select);
    r.drag(DVec3::new(20., 10., 10.), DVec3::new(25., 15., 10.));
    assert!(r.sk().points.iter().any(|p| p.pos.distance(DVec2::new(20., 10.)) < 1e-9), "converted points do not drag");
    r.extrude();
    r.vol(8000. + 10. * (800. - 36. * 16.));
    // resize the base: the converted loop and its offset follow
    let base = r.cad().doc.features[0].id;
    commands::edit_sketch(r.cad(), base);
    r.step();
    let c = r.sk().live_constraints().find(|c| matches!(c.1.kind, Constraint::Distance { value, .. } if value == 40.)).unwrap().0;
    assert!(sketch_mode::apply_modify(r.cad(), c, 60.));
    commands::exit_sketch(r.cad(), true);
    r.step();
    r.vol(12000. + 10. * (1200. - 56. * 16.));
}

#[test] fn convert_hole_edge_and_missing_edge_is_reported() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.tool(SketchTool::Circle);
    r.click(0., 0., 10.);
    r.click(4., 0.3, 10.);
    commands::start_command(r.cad(), CadCmd::ExtrudeCut);
    r.step();
    commands::commit_pm(r.cad());
    r.step();
    let id = r.cad().doc.features[2].id;
    let rad = match r.cad().doc.sketch(id).unwrap().entities[0].kind { EntityKind::Circle { radius, .. } => radius, _ => panic!() };
    r.cad().selection.clear();
    r.click(12., 5., 10.);
    crate::ui::sketch_button(r.cad());
    r.step();
    r.tool(SketchTool::Convert);
    r.click(rad * 0.6, rad * 0.8, 10.);
    r.key(KeyCode::Enter);
    assert_eq!(r.lines(), 1);
    r.extrude();
    // 10 deep hole, plus a 10 tall boss of the same circle
    r.vol(8000.);
    // suppress the hole: its edge is gone, and that must be said
    let cut = r.cad().doc.features[3].id;
    r.cad().doc.get_mut(cut).unwrap().suppressed = true;
    r.cad().needs_rebuild = true;
    r.step();
    assert!(!r.cad().out.errors.is_empty());
}

#[test] fn sketch_tools_survive_save_and_undo() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.tool(SketchTool::Convert);
    r.click(5., 3., 10.);
    r.key(KeyCode::Enter);
    let before = r.cad().doc.to_json();
    r.tool(SketchTool::Offset);
    r.click(6., 10., 10.);
    r.click(6., 4., 10.);
    r.key(KeyCode::Enter);
    assert_ne!(r.cad().doc.to_json(), before);
    let json = r.cad().doc.to_json();
    assert!(Document::from_json(&json).unwrap() == r.cad().doc);
    r.cad().undo();
    assert_eq!(r.cad().doc.to_json(), before);
}

// ---- dimensions and equations ----

#[test] fn dimension_select_drag_delete_with_smart_dimension_active() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Circle);
    r.click(0., 0., 0.);
    r.click(8., 0.3, 0.);
    r.tool(SketchTool::SmartDim);
    r.click(0., 8.02, 0.);
    r.click(15., 15., 0.);
    let c = r.cad().sketch.as_ref().unwrap().modify.clone().expect("Modify opens when placed").0;
    r.cad().sketch.as_mut().unwrap().modify = None;
    assert_eq!(r.cad().selection, vec![Sel::SkConstraint(c)], "stays selected after the box closes");
    let at = r.0.resource::<ViewInfo>().to_screen_d(DVec3::new(15., 15., 0.));
    r.0.resource_mut::<DimLabels>().0 = vec![(c, Rect::from_center_size(at, Vec2::splat(20.)))];
    r.click(15., 15., 0.);
    assert!(r.cad().sketch.as_ref().unwrap().modify.is_none(), "one click must not open Modify");
    r.drag(DVec3::new(15., 15., 0.), DVec3::new(20., 12., 0.));
    assert!(r.sk().constraints[c].label.distance(DVec2::new(20., 12.)) < 0.1);
    r.key(KeyCode::Delete);
    assert!(r.sk().constraints[c].deleted);
}

#[test] fn modify_box_equation_text() {
    use crate::equations_ui::split_partial;
    use crate::sketch_mode::equation_part;
    assert_eq!(equation_part("=\"w\"/2"), Some("\"w\"/2"));
    assert_eq!(equation_part("40=wid"), Some("wid"));
    assert_eq!(equation_part("40"), None);
    assert_eq!(split_partial("2 * wid"), ("2 * ", "wid"));
    assert_eq!(split_partial("\"a\" + \"D1@Sk"), ("\"a\" + ", "D1@Sk"));
    assert_eq!(split_partial("\"a\" * 25"), ("\"a\" * 25", ""));
}

#[test] fn mirror_by_picking_in_the_boxes() {
    let mut r = Rig::new();
    r.front_sketch();
    // An ordinary line works as the mirror line too.
    r.tool(SketchTool::Line);
    r.click(0., -15., 0.);
    r.click(0., 25., 0.);
    r.key(KeyCode::Escape);
    r.tool(SketchTool::Circle);
    r.click(12., 5., 0.);
    r.click(15., 5.2, 0.);
    crate::sketch_mode::mirror_selected(r.cad());
    assert_eq!(r.cad().sketch.as_ref().unwrap().tool, SketchTool::Mirror);
    r.click(12., 8.1, 0.);
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.mirror_list, vec![1]);
    r.cad().sketch.as_mut().unwrap().ts.mirror_pick_axis = true;
    r.click(0., 12., 0.);
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.mirror_axis, Some(0));
    crate::sketch_mode::apply_mirror(r.cad());
    assert_eq!(r.lines(), 3);
    assert_eq!(r.cad().sketch.as_ref().unwrap().tool, SketchTool::Select);
    assert_ne!(r.sk().state(), DefinitionState::OverDefined);
}

#[test] fn drag_center_rectangle_edge_with_sideways_motion() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::CenterRect);
    r.click(0., 0., 0.);
    r.click(18., 9., 0.);
    r.tool(SketchTool::Select);
    // up 4, but also sideways, which the midpoint at the origin forbids
    r.drag(DVec3::new(5., 9., 0.), DVec3::new(8., 13., 0.));
    let top = r.sk().points.iter().filter(|p| !p.deleted).map(|p| p.pos.y).fold(0., f64::max);
    assert!((top - 13.).abs() < 0.05, "top edge at {top}");
    assert!(r.sk().report.converged);
}

#[test] fn dragged_points_snap_to_middles_and_quadrants() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::Line);
    r.click(-20., 30., 0.);
    r.click(20., 30., 0.);
    r.key(KeyCode::Escape);
    r.tool(SketchTool::Circle);
    r.click(40., -3., 0.);
    r.click(45., -3., 0.);
    r.tool(SketchTool::Select);
    // The circle's center held over the middle of the line: the middle is marked.
    r.0.resource_mut::<Time>().advance_by(std::time::Duration::from_secs(1));
    r.at(DVec3::new(40., -3., 0.)); r.step();
    r.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    r.step();
    r.at(DVec3::new(0.3, 30.2, 0.)); r.step(); r.step();
    let marks = r.0.resource::<sketch_mode::SnapViz>().marks.clone();
    assert!(marks.iter().any(|(p, hit)| *hit && p.distance(DVec3::new(0., 30., 0.)) < 1e-6), "{marks:?}");
    r.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    r.step();
    let c = r.sk().center(1).unwrap();
    assert!(r.sk().p(c).distance(DVec2::new(0., 30.)) < 1e-6, "{}", r.sk().p(c));
    assert!(r.sk().live_constraints().any(|(_, x)| x.kind == Constraint::Midpoint(c, 0)));
    // A line's end dropped on the top quadrant of the circle.
    r.tool(SketchTool::Line);
    r.click(30., 60., 0.);
    r.click(38., 52., 0.);
    r.key(KeyCode::Escape);
    r.tool(SketchTool::Select);
    r.drag(DVec3::new(38., 52., 0.), DVec3::new(0.2, 35.1, 0.));
    let e = r.sk().live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. })).map(|(i, _)| i).last().unwrap();
    let (_, b) = r.sk().line_points(e).unwrap();
    assert!(r.sk().p(b).distance(DVec2::new(0., 35.)) < 1e-6, "{}", r.sk().p(b));
    assert!(r.sk().live_constraints().any(|(_, x)| x.kind == Constraint::PointOnCircle(b, 1)));
    assert!(r.sk().live_constraints().any(|(_, x)| x.kind == Constraint::VerticalPoints(c, b)));
}

#[test] fn a_click_inside_a_closed_contour_selects_its_entities() {
    let mut r = Rig::new();
    r.front_sketch();
    r.tool(SketchTool::CornerRect);
    r.click(-10., -10., 0.);
    r.click(30., 20., 0.);
    r.tool(SketchTool::Circle);
    r.click(50., 3., 0.);
    r.click(55., 3., 0.);
    r.tool(SketchTool::Select);
    r.click(17., 7., 0.);
    let mut sel: Vec<usize> = r.cad().selection.iter().filter_map(|s| if let Sel::SkEntity(e) = s { Some(*e) } else { None }).collect();
    sel.sort();
    let lines: Vec<usize> = r.sk().live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. }) && !e.construction).map(|(i, _)| i).collect();
    assert_eq!(sel, lines);
    // Inside the circle: the circle alone; outside everything: nothing.
    r.click(52., 4.5, 0.);
    let circle = r.sk().live_entities().find(|(_, e)| matches!(e.kind, EntityKind::Circle { .. })).unwrap().0;
    assert_eq!(r.cad().selection, vec![Sel::SkEntity(circle)]);
    r.click(80., 40., 0.);
    assert!(r.cad().selection.is_empty());
}

/// More contours with Ctrl, also on a face of the model; and the tools that
/// gather entities take whole contours too.
#[test] fn contours_are_gathered_by_clicks_inside() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    let z = 10.;
    r.tool(SketchTool::CornerRect);
    r.click(-18., -7., z);
    r.click(-6., 7., z);
    r.tool(SketchTool::Circle);
    r.click(3., 0., z);
    r.click(7., 0., z);
    r.tool(SketchTool::Select);
    let of = |r: &mut Rig, round: bool| -> Vec<usize> { r.sk().live_entities().filter(|(_, e)| !e.construction && e.reference.is_none() && matches!(e.kind, EntityKind::Circle { .. }) == round && !matches!(e.kind, EntityKind::Point { .. })).map(|(i, _)| i).collect() };
    let (rect, circle) = (of(&mut r, false), of(&mut r, true));
    assert_eq!((rect.len(), circle.len()), (4, 1));
    let both: Vec<usize> = { let mut v = [rect.clone(), circle.clone()].concat(); v.sort(); v };
    let picked = |r: &mut Rig| { let mut v: Vec<usize> = r.cad().selection.iter().map(|s| if let Sel::SkEntity(e) = s { *e } else { panic!("{s:?}") }).collect(); v.sort(); v };
    let ctrl = |r: &mut Rig, down: bool| { let mut k = r.0.resource_mut::<ButtonInput<KeyCode>>(); if down { k.press(KeyCode::ControlLeft) } else { k.release(KeyCode::ControlLeft) } };
    r.click(-9., 3., z);
    assert_eq!(picked(&mut r), rect);
    ctrl(&mut r, true);
    r.click(4.5, 1.5, z);
    assert_eq!(picked(&mut r), both);
    // Again with Ctrl: out. Without, it alone.
    r.click(-9., 3., z);
    assert_eq!(picked(&mut r), circle);
    ctrl(&mut r, false);
    r.click(-9., 3., z);
    assert_eq!(picked(&mut r), rect);

    // Mirror with that selected asks for the line: the circle is added still.
    let list = |r: &mut Rig| { let mut v = r.cad().sketch.as_ref().unwrap().ts.mirror_list.clone(); v.sort(); v };
    sketch_mode::mirror_selected(r.cad());
    assert!(r.cad().sketch.as_ref().unwrap().ts.mirror_pick_axis);
    r.click(4.5, 1.5, z);
    assert_eq!(list(&mut r), both);
    // With nothing selected before, one contour after another, and out again.
    r.cad().selection.clear();
    sketch_mode::mirror_selected(r.cad());
    r.click(-9., 3., z);
    r.click(4.5, 1.5, z);
    assert_eq!(list(&mut r), both);
    r.click(-9., 3., z);
    assert_eq!(list(&mut r), circle);
    for kind in [Xform::Move, Xform::Copy, Xform::Rotate, Xform::Scale, Xform::Linear, Xform::Circular] {
        r.cad().selection.clear();
        sketch_mode::start_xform(r.cad(), kind);
        r.click(-9., 3., z);
        r.click(4.5, 1.5, z);
        assert_eq!(list(&mut r), both, "{kind:?}");
    }

    // Offset: the first click inside takes the contour, not the face; the
    // next says the side; with Ctrl another contour.
    r.cad().selection.clear();
    r.tool(SketchTool::Offset);
    let picks = |r: &mut Rig| { let t = &r.cad().sketch.as_ref().unwrap().ts; let mut v = t.offset_picks.clone(); v.sort(); (v, t.offset_shapes.len(), t.offset_side.is_some()) };
    r.click(-9., 3., z);
    assert_eq!(picks(&mut r), (rect.clone(), 0, false));
    r.click(4.5, 1.5, z);
    assert_eq!(picks(&mut r), (rect.clone(), 0, true));
    ctrl(&mut r, true);
    r.click(4.5, 1.5, z);
    ctrl(&mut r, false);
    assert_eq!(picks(&mut r).0, both);
}

/// Sketch Fillet and Chamfer: a click inside takes all corners of a contour.
#[test] fn all_corners_of_a_contour_are_rounded() {
    for (tool, round) in [(SketchTool::Fillet, true), (SketchTool::Chamfer, false)] {
        let mut r = Rig::new();
        r.block();
        r.sketch_on_top_face();
        r.tool(SketchTool::CornerRect);
        r.click(-18., -7., 10.);
        r.click(-4., 7., 10.);
        r.click(4., -7., 10.);
        r.click(18., 7., 10.);
        let corners = |r: &mut Rig| r.cad().sketch.as_ref().unwrap().ts.corners.len();
        r.cad().selection.clear();
        r.tool(tool);
        r.click(-9., 3., 10.);
        assert_eq!(corners(&mut r), 4);
        r.click(9., 3., 10.);
        assert_eq!(corners(&mut r), 8);
        // Again: out. One corner clicked is left out of the others.
        r.click(9., 3., 10.);
        assert_eq!(corners(&mut r), 4);
        r.click(-18., -7., 10.);
        assert_eq!(corners(&mut r), 3);
        r.click(-9., 3., 10.);
        assert_eq!(corners(&mut r), 4);
        let count = |r: &mut Rig| r.sk().live_entities().filter(|(_, e)| !e.construction && matches!((&e.kind, round), (EntityKind::Arc { .. }, true) | (EntityKind::Line { .. }, false))).count();
        let before = count(&mut r);
        r.key(KeyCode::Enter);
        assert_eq!(count(&mut r), before + 4, "{tool:?}");
        if round {
            let radii = r.sk().live_constraints().filter(|c| matches!(c.1.kind, Constraint::Radius { .. })).count();
            assert_eq!(radii, 1, "one dimension for the four");
        }
        // The contour selected before the tool: the same.
        r.tool(SketchTool::Select);
        r.click(9., 3., 10.);
        let picked = r.cad().selection.clone();
        assert_eq!(picked.len(), 4);
        r.cad().sketch.as_mut().unwrap().tool = tool;
        sketch_mode::take_selection(r.cad(), &picked);
        assert_eq!(corners(&mut r), 4);
    }
}

#[test] fn dropping_a_line_on_a_model_edge_adds_a_relation() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.tool(SketchTool::CenterRect);
    r.click(0., 0., 10.);
    r.click(12., 6., 10.);
    r.tool(SketchTool::Select);
    r.drag(DVec3::new(4., 6., 10.), DVec3::new(4.5, 9.8, 10.));
    let top = r.sk().points.iter().filter(|p| !p.deleted).map(|p| p.pos.y).fold(0., f64::max);
    assert!((top - 10.).abs() < 1e-6, "top edge at {top}");
    assert!(r.sk().live_entities().any(|e| e.1.reference.is_some()), "kept as a reference");
    assert_ne!(r.sk().state(), DefinitionState::OverDefined);
}

#[test] fn relation_between_a_line_and_a_model_edge() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.tool(SketchTool::Line);
    r.click(-8., 2., 10.);
    r.click(7., 5., 10.);
    r.key(KeyCode::Escape);
    r.tool(SketchTool::Select);
    r.click(-4., 2.8, 10.);
    r.0.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ControlLeft);
    // the edge at y = 10, away from its midpoint and ends
    r.at(DVec3::new(9., 10., 10.));
    r.step();
    r.0.resource_mut::<Time>().advance_by(std::time::Duration::from_secs(1));
    r.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    r.step();
    r.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    r.step();
    assert_eq!(r.cad().selection.len(), 2, "{:?}", r.cad().selection);
    let sel = r.cad().selection.clone();
    let rels = sketch_mode::available_relations(r.sk(), &sel);
    let parallel = rels.into_iter().find(|x| x.0 == "Parallel").expect("Parallel offered").1;
    sketch_mode::add_relation(r.cad(), parallel);
    let d = r.sk().line_dir(0).unwrap();
    assert!(d.y.abs() < 1e-6, "{d}");
}

impl Rig {
    /// Sketch on the Front plane, behind the 40 x 20 block's far face.
    fn sketch_behind(&mut self) {
        commands::start_sketch(self.cad(), PlaneRef::Std(StdPlane::Front), AfterSketch::None);
        self.step();
    }
    fn on_line(&mut self) -> usize { self.sk().live_constraints().filter(|(_, c)| matches!(c.kind, Constraint::PointOnLine(..))).count() }
}

#[test] fn vertical_line_stops_at_a_model_edge() {
    let mut r = Rig::new();
    r.block();
    r.sketch_behind();
    r.tool(SketchTool::Line);
    r.click(7., 25., 0.);
    r.click(7.1, 10.3, 0.);
    r.tool(SketchTool::Select);
    assert_eq!(r.on_line(), 1);
    assert!(r.sk().live_constraints().any(|(_, c)| matches!(c.kind, Constraint::Vertical(_))));
}

#[test] fn dragging_onto_an_edge_behind_a_face_adds_a_relation() {
    let mut r = Rig::new();
    r.block();
    r.sketch_behind();
    r.tool(SketchTool::Line);
    r.click(5., 30., 0.);
    r.click(9., 18., 0.);
    r.tool(SketchTool::Select);
    r.step();
    // Seen from a little above, the far bottom edge is covered by the block.
    r.look(Quat::from_rotation_y(0.3) * Quat::from_rotation_x(-0.3));
    r.step();
    let p = r.sk().points.iter().position(|p| p.pos.distance(DVec2::new(9., 18.)) < 1e-6).unwrap();
    let from = r.sk().p(p).extend(0.);
    r.drag(from, DVec3::new(6., -10., 0.));
    assert_eq!(r.on_line(), 1, "{:?}", r.cad().status);
    assert!((r.sk().p(p).y + 10.).abs() < 1e-6);
}

#[test] fn a_coincident_partner_does_not_block_snapping() {
    let mut r = Rig::new();
    r.block();
    r.sketch_behind();
    r.tool(SketchTool::Select);
    let sk = r.cad().active_sketch_mut().unwrap();
    let p = [(5., 30.), (9., 18.), (9., 18.), (14., 30.)].map(|(x, y)| sk.add_point(DVec2::new(x, y)));
    sk.add_line(p[0], p[1], false);
    sk.add_line(p[2], p[3], false);
    sk.add_constraint(Constraint::Coincident(p[1], p[2]), DVec2::ZERO);
    sk.solve();
    r.drag(DVec3::new(9., 18., 0.), DVec3::new(8., 10.2, 0.));
    assert_eq!(r.on_line(), 1, "{:?}", r.cad().status);
}

#[test]
fn perspective_round_trip() {
    let vi = ViewInfo { target: Vec3::new(1., 2., 3.), rot: Quat::from_rotation_y(0.4), scale: 0.1, eye: Some(250.), viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true, reach: 1.0 };
    let s = Vec2::new(120., 640.);
    let (o, d) = vi.ray(s);
    for t in [-100., 0., 300.] {
        let p = o + d * t;
        assert!(vi.to_screen(p).distance(s) < 0.05, "{:?}", vi.to_screen(p));
        assert!((vi.depth(p) - t).abs() < 0.01);
    }
}

#[test]
fn offset_other_side() {
    let mut s = Sketch::new();
    let (a, b) = (s.add_point(DVec2::ZERO), s.add_point(DVec2::new(10., 0.)));
    let e = s.add_line(a, b, false);
    let p = mendy_document::sketch_ops::other_side(&s, e, DVec2::new(3., 2.));
    assert!(p.distance(DVec2::new(3., -2.)) < 1e-9);
}

// ---------------------------------------------------------------------
// Assemblies
// ---------------------------------------------------------------------

/// A 20 × 10 × 5 block, with a corner at its origin.
fn block_part() -> Document {
    let mut d = Document::new("Block");
    let mut s = Sketch::new();
    let p: Vec<_> = [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
    d
}

impl Rig {
    fn frame(&mut self) {
        self.0.run_system_once(crate::assembly::assembly_input).unwrap();
        self.step();
    }
    fn insert_block(&mut self) {
        let text = Ok(block_part().to_json());
        crate::assembly::inserted(self.cad(), crate::platform::Opened { pick: crate::platform::Pick::Component, name: "Block.mendy".into(), path: Some("/nowhere/Block.mendy".into()), text, bytes: None });
        self.frame();
    }
    fn pose(&mut self, i: usize) -> DVec3 {
        self.cad().asm.as_ref().unwrap().a.comps[i].pose.t
    }
}

/// The extrusion depth of the part used by the assembly's first part.
fn block_depth(r: &mut Rig) -> f64 {
    let a = &r.cad().asm.as_ref().unwrap().a;
    a.parts[0].doc.features.iter().find_map(|f| match &f.kind { FeatureKind::Extrude { params, .. } => Some(params.depth), _ => None }).unwrap()
}

fn block_of(depth: f64) -> String {
    let mut d = block_part();
    for f in &mut d.features {
        if let FeatureKind::Extrude { params, .. } = &mut f.kind {
            params.depth = depth;
        }
    }
    d.to_json()
}

#[test]
fn a_part_saved_elsewhere_comes_into_the_assembly() {
    let dir = std::env::temp_dir().join(format!("mendy-reload-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Block.mendy");
    std::fs::write(&file, block_of(5.0)).unwrap();
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    let insert = |r: &mut Rig| {
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string());
        crate::assembly::inserted(r.cad(), crate::platform::Opened { pick: crate::platform::Pick::Component, name: "Block.mendy".into(), path: Some(file.clone()), text, bytes: None });
        r.frame();
    };
    insert(&mut r);
    let volume = |r: &mut Rig| r.cad().out.bodies.iter().map(|b| b.volume).sum::<f64>();
    assert!((volume(&mut r) - 1000.0).abs() < 1.0, "{}", volume(&mut r));
    // Nothing changed: nothing is read again (and nothing built again).
    assert!(!crate::assembly::reload_parts(r.cad()));
    // Saved in another window: Rebuild brings it in.
    std::fs::write(&file, block_of(12.0)).unwrap();
    assert!(crate::assembly::reload_parts(r.cad()));
    r.frame();
    assert_eq!(block_depth(&mut r), 12.0);
    assert!((volume(&mut r) - 2400.0).abs() < 1.0, "{}", volume(&mut r));
    assert!(!crate::assembly::reload_parts(r.cad()));
    // Saved again, then inserted again: the new component and the old one
    // are both as saved now.
    std::fs::write(&file, block_of(8.0)).unwrap();
    insert(&mut r);
    assert_eq!(r.cad().asm.as_ref().unwrap().a.parts.len(), 1);
    assert_eq!(block_depth(&mut r), 8.0);
    assert!((volume(&mut r) - 3200.0).abs() < 1.0, "{}", volume(&mut r));
    // Issue #75: changed in a tab of its own and not saved yet: Rebuild, or
    // coming back to the assembly, brings that in, too.
    crate::commands::part_opened(r.cad(), crate::platform::Opened { pick: crate::platform::Pick::Part, name: "Block.mendy".into(), path: Some(file.clone()), text: std::fs::read_to_string(&file).map_err(|e| e.to_string()), bytes: None });
    assert!(!r.cad().in_assembly() && r.cad().tabs.len() == 1);
    for f in &mut r.cad().doc.features {
        if let FeatureKind::Extrude { params, .. } = &mut f.kind {
            params.depth = 15.0;
        }
    }
    r.cad().dirty_file = true;
    crate::tabs::switch(r.cad(), 0);
    r.frame();
    assert_eq!(block_depth(&mut r), 15.0);
    assert!((volume(&mut r) - 6000.0).abs() < 1.0, "{}", volume(&mut r));
    assert!(!crate::assembly::reload_parts(r.cad()));
    // Its file is written from that tab, not by the assembly.
    assert!(!r.cad().asm.as_ref().unwrap().a.parts[0].dirty);
    // Closed there without saving: as in the file again.
    r.cad().tabs.clear();
    assert!(crate::assembly::reload_parts(r.cad()));
    r.frame();
    assert_eq!(block_depth(&mut r), 8.0);
    // Changed in the assembly and not saved: that is kept.
    r.cad().asm.as_mut().unwrap().a.parts[0].dirty = true;
    std::fs::write(&file, block_of(3.0)).unwrap();
    assert!(!crate::assembly::reload_parts(r.cad()));
    assert_eq!(block_depth(&mut r), 8.0);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn components_and_documents_are_renamed() {
    let dir = std::env::temp_dir().join(format!("mendy-rename-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Block.mendy");
    std::fs::write(&file, block_of(5.0)).unwrap();
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string());
    crate::assembly::inserted(r.cad(), crate::platform::Opened { pick: crate::platform::Pick::Component, name: "Block.mendy".into(), path: Some(file.clone()), text, bytes: None });
    r.frame();
    let comp = r.cad().asm.as_ref().unwrap().a.comps[0].id;
    let name = |r: &mut Rig| r.cad().asm.as_ref().unwrap().a.comp_name(comp);
    // A component of a file: a name of its own; the file keeps its name.
    crate::assembly::rename(r.cad(), comp, "Left Block");
    assert_eq!(name(&mut r), "Left Block<1>");
    assert!(file.exists());
    crate::assembly::rename(r.cad(), comp, "");
    assert_eq!(name(&mut r), "Block<1>");
    // The assembly, not saved: only its name.
    commands::rename_document(r.cad(), "Robot");
    assert_eq!(r.cad().asm.as_ref().unwrap().a.name, "Robot");
    // The part, opened from it: its file is renamed, and the assembly follows.
    crate::assembly::open_comp(r.cad(), comp, false);
    r.step();
    commands::rename_document(r.cad(), "Base");
    assert!(!file.exists() && dir.join("Base.mendy").exists());
    assert_eq!(r.cad().doc.name, "Base");
    // A name in use is refused.
    std::fs::write(dir.join("Other.mendy"), block_of(2.0)).unwrap();
    commands::rename_document(r.cad(), "Other");
    assert_eq!(r.cad().doc.name, "Base");
    assert!(crate::assembly::back(r.cad()));
    r.frame();
    assert_eq!(name(&mut r), "Base<1>");
    let path = r.cad().asm.as_ref().unwrap().a.parts[0].path.clone().unwrap();
    assert!(path.ends_with("Base.mendy"), "{path}");
    assert!(r.cad().dirty_file, "the assembly has changed");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn assembly_drags_and_undoes() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    r.insert_block();
    r.insert_block();
    // The same file is one part; the second component stands clear of the first.
    let a = &r.cad().asm.as_ref().unwrap().a;
    assert_eq!((a.parts.len(), a.comps.len()), (1, 2));
    assert!(r.pose(1).distance(DVec3::new(30.0, 0.0, 0.0)) < 1e-3);
    assert_eq!(r.cad().out.bodies.len(), 2);
    let drag = |r: &mut Rig, from: DVec3, to: DVec3| {
        r.at(from);
        r.frame();
        r.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        r.frame();
        for k in 1..=4 {
            r.at(from.lerp(to, k as f64 / 4.0));
            r.frame();
        }
        r.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
        r.frame();
    };
    // The first is fixed, the second follows the mouse.
    drag(&mut r, DVec3::new(10.0, 5.0, 5.0), DVec3::new(10.0, 25.0, 5.0));
    assert_eq!(r.pose(0), DVec3::ZERO);
    drag(&mut r, DVec3::new(40.0, 5.0, 5.0), DVec3::new(40.0, 25.0, 5.0));
    assert!(r.pose(1).distance(DVec3::new(30.0, 20.0, 0.0)) < 0.05, "{}", r.pose(1));
    r.cad().undo();
    r.frame();
    assert!(r.pose(1).distance(DVec3::new(30.0, 0.0, 0.0)) < 1e-3);
}

/// Move Component: a drag held to the axis of the assembly nearest to how
/// the mouse goes, and a move by numbers.
#[test]
fn move_component_along_xyz_and_by_delta() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    r.insert_block();
    r.insert_block();
    let second = r.cad().asm.as_ref().unwrap().a.comps[1].id;
    crate::assembly::start_move(r.cad(), false);
    r.step();
    crate::assembly::move_for_tests(r.cad(), crate::assembly::MoveHow::AlongXyz, vec![], [0.0; 3], false);
    // Mostly up, a little sideways: it goes up only.
    r.at(DVec3::new(40.0, 5.0, 5.0));
    r.frame();
    r.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    r.frame();
    for k in 1..=4 {
        r.at(DVec3::new(40.0, 5.0, 5.0).lerp(DVec3::new(43.0, 25.0, 5.0), k as f64 / 4.0));
        r.frame();
    }
    r.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    r.frame();
    assert!(r.pose(1).distance(DVec3::new(30.0, 20.0, 0.0)) < 0.05, "{}", r.pose(1));
    // By numbers, and it stays when the command closes.
    assert!(crate::assembly::move_for_tests(r.cad(), crate::assembly::MoveHow::Delta, vec![second], [0.0, 0.0, 7.0], true));
    r.step();
    crate::assembly::commit(r.cad());
    r.frame();
    assert!(r.pose(1).distance(DVec3::new(30.0, 20.0, 7.0)) < 0.05, "{}", r.pose(1));
    assert_eq!(r.pose(0), DVec3::ZERO);
}

/// Tablet mode: while Move Component is open, a finger on a component that
/// can move drags it; on a fixed one, or without the command, it does not.
#[test]
fn a_finger_finds_the_component_to_move() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    r.insert_block();
    r.insert_block();
    r.at(DVec3::new(40.0, 5.0, 5.0));
    r.frame();
    assert!(!crate::assembly::moves_by_hand(r.cad()));
    crate::assembly::start_move(r.cad(), false);
    r.frame();
    r.at(DVec3::new(40.5, 5.0, 5.0));
    r.frame();
    assert!(crate::assembly::moves_by_hand(r.cad()) && crate::assembly::movable_under(r.cad()));
    // The first component is fixed.
    r.at(DVec3::new(10.0, 5.0, 5.0));
    r.frame();
    r.frame();
    assert!(r.cad().hover.is_some() && !crate::assembly::movable_under(r.cad()));
    // Only in tablet mode.
    let p = crate::touch::place(r.cad());
    assert_eq!((p.parts, p.drags), (crate::tablet::on(), crate::tablet::on()));
}

/// Component patterns that follow a pattern of a part, the points of a
/// sketch, a curve, and a chain round a square.
#[test]
fn driven_component_patterns() {
    use mendy_document::assembly::*;
    let mut plate = block_part();
    plate.name = "Plate".into();
    let ext = plate.features[1].id;
    let lp = plate.add_feature(FeatureKind::LinearPattern { features: vec![ext], dir: AxisRef::Std(StdAxis::X), reverse: false, spacing: 30.0, count: 3, dir2: None, more: Default::default() });
    let mut s = Sketch::new();
    for (x, y) in [(0.0, 0.0), (100.0, 0.0), (100.0, 40.0)] {
        let p = s.add_point(DVec2::new(x, y));
        s.add_entity(EntityKind::Point { p }, false);
    }
    let dots = plate.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: s });
    let mut s = Sketch::new();
    let c: Vec<_> = [(0.0, 0.0), (80.0, 0.0), (80.0, 80.0), (0.0, 80.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(c[i], c[(i + 1) % 4], false);
    }
    let square = plate.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: s });
    let mut a = Assembly::new("Driven");
    let pp = a.add_part(plate, None);
    let base = a.add_comp(pp, Pose::default());
    let pin_part = a.add_part(block_part(), None);
    let pin = a.add_comp(pin_part, Pose::default());
    let mut r = Rig::new();
    crate::assembly::opened(r.cad(), crate::platform::Opened { pick: crate::platform::Pick::Part, name: "Driven.mendyasm".into(), path: None, text: Ok(a.to_json()), bytes: None });
    r.cad().home = false;
    r.frame();
    let made = |r: &mut Rig, id: u32| -> Vec<Pose> {
        let a = &r.cad().asm.as_ref().unwrap().a;
        let mut v: Vec<(u32, Pose)> = a.comps.iter().filter_map(|c| Some((c.made_by.filter(|m| m.pattern == id)?.n, c.pose))).collect();
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    };
    let add = |r: &mut Rig, driven: Driven, step: f64, count: u32| -> u32 {
        let a = &mut r.cad().asm.as_mut().unwrap().a;
        let id = a.new_id();
        a.patterns.push(Pattern { id, name: format!("P{id}"), circular: false, along: Along::Std(StdAxis::X), reverse: false, step, count, seeds: vec![pin], mirror: None, driven: Some(driven) });
        a.sync_pattern(id);
        r.cad().needs_rebuild = true;
        r.frame();
        r.frame();
        id
    };
    // Where the part's pattern put its copies: 30 and 60 along X.
    let p = add(&mut r, Driven::Feature { comp: base, feature: lp }, 0.0, 1);
    let m = made(&mut r, p);
    assert_eq!(m.len(), 2, "{:?}", r.cad().asm.as_ref().unwrap().errors_for_tests());
    assert!(m[0].t.distance(DVec3::new(30.0, 0.0, 0.0)) < 1e-6 && m[1].t.distance(DVec3::new(60.0, 0.0, 0.0)) < 1e-6, "{m:?}");
    // At the points of the sketch but the one the pin's origin is at.
    let p = add(&mut r, Driven::Sketch { comp: base, sketch: dots, origin: true }, 0.0, 1);
    let m = made(&mut r, p);
    assert_eq!(m.len(), 2, "{:?}", r.cad().asm.as_ref().unwrap().errors_for_tests());
    let mut far: Vec<f64> = m.iter().map(|x| x.t.length()).collect();
    far.sort_by(f64::total_cmp);
    assert!((far[0] - 100.0).abs() < 1e-6 && (far[1] - 100f64.hypot(40.0)).abs() < 1e-6, "{far:?}");
    // Four spread round the square, each turned a quarter more.
    let p = add(&mut r, Driven::Curve { path: PathRef::Sketch { comp: base, sketch: square }, equal: true, turn: true }, 10.0, 4);
    let m = made(&mut r, p);
    assert_eq!(m.len(), 3, "{:?}", r.cad().asm.as_ref().unwrap().errors_for_tests());
    for (x, want) in m.iter().zip([90.0, 180.0, 90.0]) {
        let turned = x.q.angle_between(DQuat::IDENTITY).to_degrees();
        assert!((turned - want).abs() < 1e-3, "{turned} {want}");
    }
    // A chain of pitch 20 round 320 mm: 16 links, each pin on the square.
    let p = add(&mut r, Driven::Chain { path: PathRef::Sketch { comp: base, sketch: square }, fill: true, pins: None }, 20.0, 2);
    let m = made(&mut r, p);
    assert_eq!(m.len() + 1, 16, "{:?}", r.cad().asm.as_ref().unwrap().errors_for_tests());
    for x in &m {
        let q = x.t;
        let on = [q.x.abs(), (q.x - 80.0).abs(), q.z.abs(), (q.z.abs() - 80.0).abs()].into_iter().fold(f64::MAX, f64::min);
        assert!(on < 1e-6 && q.y.abs() < 1e-6, "{q}");
    }
    // The part's pattern made longer: the components follow.
    let r2 = &mut r;
    if let Some(a) = r2.cad().asm.as_mut() {
        let slot = a.a.parts.iter_mut().find(|s| s.id == pp).unwrap();
        let doc = std::sync::Arc::make_mut(&mut slot.doc);
        if let FeatureKind::LinearPattern { count, .. } = &mut doc.features.iter_mut().find(|f| f.id == lp).unwrap().kind {
            *count = 5;
        }
    }
    crate::assembly::forget_built(r.cad());
    r.cad().needs_rebuild = true;
    r.frame();
    r.frame();
    let first = r.cad().asm.as_ref().unwrap().a.patterns[0].id;
    assert_eq!(made(&mut r, first).len(), 4);
}

#[test]
fn part_edited_in_assembly() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.insert_block();
    r.insert_block();
    let id = r.cad().asm.as_ref().unwrap().a.comps[0].id;
    crate::assembly::open_comp(r.cad(), id, true);
    r.step();
    assert!(!r.cad().in_assembly());
    assert_eq!(r.cad().out.bodies.len(), 1);
    // Around it stands the other one.
    assert_eq!(r.cad().ghost.as_ref().unwrap().bodies.len(), 1);
    r.cad().checkpoint();
    if let FeatureKind::Extrude { params, .. } = &mut r.cad().doc.features[1].kind {
        params.depth = 8.0;
    }
    r.cad().needs_rebuild = true;
    r.step();
    assert!(crate::assembly::back(r.cad()));
    r.frame();
    assert!(r.cad().in_assembly() && r.cad().dirty_file);
    // Both components are of the part that changed.
    let vol = r.cad().out.volume;
    assert!((vol - 2.0 * 20.0 * 10.0 * 8.0).abs() < 1e-6, "{vol}");
}

/// The changes to a part of an assembly are kept there, or thrown away.
#[test]
fn the_changes_to_a_part_can_be_rejected() {
    use crate::platform::Answer;
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.insert_block();
    let id = r.cad().asm.as_ref().unwrap().a.comps[0].id;
    let volume = |r: &mut Rig| {
        r.frame();
        assert!(r.cad().in_assembly());
        r.cad().out.volume
    };
    let was = volume(&mut r);
    let deeper = |r: &mut Rig, around: bool| {
        crate::assembly::open_comp(r.cad(), id, around);
        r.step();
        r.cad().checkpoint();
        if let FeatureKind::Extrude { params, .. } = &mut r.cad().doc.features[1].kind {
            params.depth += 3.0;
        }
        r.cad().dirty_file = true;
        r.cad().needs_rebuild = true;
        r.step();
    };
    // Looked at only: no question.
    crate::assembly::open_comp(r.cad(), id, false);
    r.step();
    crate::assembly::leave(r.cad(), false);
    assert!(r.cad().prompt.is_none() && r.cad().in_assembly());
    for (answer, factor) in [(Answer::Discard, 1.0), (Answer::Save, 1.6)] {
        deeper(&mut r, false);
        crate::assembly::leave(r.cad(), false);
        assert!(r.cad().prompt.is_some() && !r.cad().in_assembly());
        crate::prompt::answer(r.cad(), Answer::Cancel);
        assert!(r.cad().prompt.is_none() && !r.cad().in_assembly(), "still in the part");
        crate::assembly::leave(r.cad(), false);
        crate::prompt::answer(r.cad(), answer);
        let now = volume(&mut r);
        assert!((now - was * factor).abs() < 1e-6, "{now} {was}");
    }
    // In its place it is kept without a question; the cross asks.
    deeper(&mut r, true);
    crate::assembly::leave(r.cad(), false);
    assert!((volume(&mut r) - was * 2.2).abs() < 1e-6);
    deeper(&mut r, true);
    crate::assembly::leave(r.cad(), true);
    assert!(r.cad().prompt.is_some());
    crate::prompt::answer(r.cad(), Answer::Discard);
    assert!((volume(&mut r) - was * 2.2).abs() < 1e-6);
}

#[test]
fn a_new_part_in_an_assembly_takes_the_other_components() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    // A 20 x 10 x 5 block, its top at z = 5 (toward the eye).
    r.insert_block();
    crate::assembly::new_part(r.cad());
    r.step();
    assert!(!r.cad().in_assembly());
    assert_eq!(r.cad().ghost.as_ref().unwrap().bodies.len(), 1);
    // Sketch, then the top face of the block: the sketch is on it.
    r.cad().awaiting_sketch_plane = true;
    r.click(14., 3., 5.);
    let f = r.cad().sketch.as_ref().expect("a sketch on the block").frame;
    assert!(f.normal().distance(DVec3::Z) < 1e-9 && (f.origin.z - 5.).abs() < 1e-9, "{f:?}");
    r.step();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    // A line from near its corner: it starts on the corner.
    r.tool(SketchTool::Line);
    r.click(20.3, 10.2, 5.);
    r.click(30., 14., 5.);
    r.key(KeyCode::Escape);
    let corner = f.to_local(DVec3::new(20., 10., 5.));
    let sk = r.cad().active_sketch().unwrap().clone();
    assert!(sk.live_entities().flat_map(|(i, _)| sk.entity_points(i)).any(|p| sk.p(p).distance(corner) < 1e-9), "no point on the corner");
    // Convert Entities: an edge of the block, copied where it is.
    r.tool(SketchTool::Convert);
    r.click(6., 0.15, 5.);
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.ghost_convert.len(), 1);
    assert!(r.cad().sketch.as_ref().unwrap().ts.pending(), "OK would do nothing");
    sketch_mode::apply_tool(r.cad());
    let sk = r.cad().active_sketch().unwrap().clone();
    let (a, b) = (f.to_local(DVec3::new(0., 0., 5.)), f.to_local(DVec3::new(20., 0., 5.)));
    let copied = sk.live_entities().any(|(_, e)| matches!(e.kind, EntityKind::Line { a: p, b: q } if sk.p(p).distance(a).min(sk.p(p).distance(b)) < 1e-6 && sk.p(q).distance(a).min(sk.p(q).distance(b)) < 1e-6 && sk.points[p].fixed && sk.points[q].fixed));
    assert!(copied, "the bottom edge of the block was not copied");
    // Given up: neither the sketch nor its plane stays.
    commands::exit_sketch(r.cad(), false);
    assert!(!r.cad().doc.features.iter().any(|f| matches!(f.kind, FeatureKind::Sketch { .. } | FeatureKind::Extra(_))), "{:?}", r.cad().doc.features.iter().map(|f| f.kind.base_name()).collect::<Vec<_>>());
}

/// In a new part of an assembly, a face of another component takes a
/// sketch however it is asked for: picked, then Sketch; right-click, Sketch;
/// Extruded Boss/Base, then the face.
#[test]
fn a_face_of_another_component_takes_a_sketch() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.insert_block();
    crate::assembly::new_part(r.cad());
    r.step();
    let on_top = |r: &mut Rig| {
        let f = r.cad().sketch.as_ref().expect("a sketch on the block").frame;
        assert!(f.normal().distance(DVec3::Z) < 1e-9 && (f.origin.z - 5.).abs() < 1e-9, "{f:?}");
    };
    // Picked, then the Sketch button.
    r.click(14., 3., 5.);
    assert!(r.cad().ghost_face.is_some(), "{}", r.cad().status);
    crate::ui::sketch_button(r.cad());
    on_top(&mut r);
    assert!(r.cad().ghost_face.is_none());
    commands::exit_sketch(r.cad(), false);
    r.step();
    // Right-clicked: its menu is for that face.
    r.at(DVec3::new(14., 3., 5.));
    r.step();
    r.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Right);
    r.step();
    r.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Right);
    r.step();
    assert!(r.cad().context_ghost.is_some() && r.cad().context_menu.is_some_and(|m| m.1.is_none()));
    r.cad().context_menu = None;
    // Extruded Boss/Base first, then the face: the sketch, then the extrusion.
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    r.click(14., 3., 5.);
    on_top(&mut r);
    assert!(matches!(r.cad().sketch.as_ref().unwrap().after, AfterSketch::Command(CadCmd::ExtrudeBoss)));
}

/// Issue #11: Edit in Place, a sketch on a face of the part, Convert
/// Entities on an edge of another component, OK (Enter): the edge is copied.
#[test]
fn an_edge_of_another_component_converts_when_editing_in_place() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.insert_block();
    r.insert_block();
    // The second block apart from the first, in front of it and aside.
    r.cad().asm.as_mut().unwrap().a.comps[1].pose.t = DVec3::new(5., 3., 10.);
    let id = r.cad().asm.as_ref().unwrap().a.comps[0].id;
    crate::assembly::open_comp(r.cad(), id, true);
    r.step();
    assert_eq!(r.cad().ghost.as_ref().unwrap().bodies.len(), 1);
    // A sketch on the top face of the part edited, clear of the other block.
    r.cad().awaiting_sketch_plane = true;
    r.click(2., 8., 5.);
    let f = r.cad().sketch.as_ref().expect("a sketch on the face").frame;
    assert!((f.origin.z - 5.).abs() < 1e-9, "{f:?}");
    r.step();
    // Its bottom edge lies over that face: the edge is taken, not the face.
    r.tool(SketchTool::Convert);
    r.click(10., 3., 15.);
    let ts = &r.cad().sketch.as_ref().unwrap().ts;
    assert!(ts.convert.is_empty(), "{:?}", ts.convert);
    assert_eq!(ts.ghost_convert.len(), 1);
    r.key(KeyCode::Enter);
    let sk = r.cad().active_sketch().unwrap().clone();
    let (a, b) = (f.to_local(DVec3::new(5., 3., 5.)), f.to_local(DVec3::new(25., 3., 5.)));
    let copied = sk.live_entities().any(|(_, e)| matches!(e.kind, EntityKind::Line { a: p, b: q } if sk.p(p).distance(a).min(sk.p(p).distance(b)) < 1e-6 && sk.p(q).distance(a).min(sk.p(q).distance(b)) < 1e-6));
    assert!(copied, "the edge of the other block was not copied: {}", r.cad().status);
    commands::exit_sketch(r.cad(), true);
    r.step();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    assert!(r.cad().doc.features.iter().any(|f| matches!(&f.kind, FeatureKind::Sketch { sketch, .. } if sketch.live_entities().count() == 1)));
}

#[test]
fn subassembly_opened_and_changed() {
    use mendy_document::assembly::*;
    let mut inner = Assembly::new("Inner");
    let part = inner.add_part(block_part(), None);
    inner.add_comp(part, Pose::default());
    inner.add_comp(part, Pose { t: DVec3::Y * 40.0, ..Default::default() });
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    let file = || crate::platform::Opened { pick: crate::platform::Pick::Component, name: "Inner.mendyasm".into(), path: None, text: Ok(inner.to_json()), bytes: None };
    crate::assembly::inserted(r.cad(), file());
    r.frame();
    assert_eq!((r.cad().out.bodies.len(), r.cad().asm.as_ref().unwrap().a.comps.len()), (2, 1));
    r.insert_block();
    let c = r.cad().asm.as_ref().unwrap().a.comps[0].id;
    crate::assembly::open_comp(r.cad(), c, true);
    r.frame();
    assert_eq!(r.cad().asm.as_ref().unwrap().way_back(), Some("Assem1"));
    assert_eq!(r.cad().out.bodies.len(), 2);
    // One of its two blocks goes.
    r.cad().selection = vec![Sel::Face(r.cad().out.faces.len() - 1)];
    crate::assembly::delete_selected(r.cad());
    r.frame();
    assert_eq!(r.cad().out.bodies.len(), 1);
    assert!(crate::assembly::back(r.cad()));
    r.frame();
    assert_eq!(r.cad().asm.as_ref().unwrap().way_back(), None);
    assert_eq!(r.cad().out.bodies.len(), 2);
    // The kernel agrees, body by body.
    let centers: Vec<DVec3> = r.cad().out.bodies.iter().map(|b| b.center).collect();
    let props = r.0.get_non_send::<KernelRes>().unwrap().0.body_props();
    assert!(props.iter().zip(&centers).all(|(p, c)| p.center.distance(*c) < 1e-6));
}

#[test]
fn bodies_saved_as_assembly() {
    let dir = std::env::temp_dir().join(format!("mendy-bodies-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = block_part();
    let mut s = Sketch::new();
    let p: Vec<_> = [(50.0, 0.0), (60.0, 0.0), (60.0, 10.0), (50.0, 10.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let id = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    let boss = doc.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
    let source = dir.join("Block.mcpart");
    std::fs::write(&source, doc.to_json()).unwrap();
    let load = |r: &mut Rig, name: &str| {
        let path = dir.join(name);
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        commands::part_opened(r.cad(), crate::platform::Opened { pick: crate::platform::Pick::Part, name: name.into(), path: Some(path), text, bytes: None });
        r.frame();
        // A file just opened is built on another thread.
        r.build_frames();
    };
    let mut r = Rig::new();
    load(&mut r, "Block.mcpart");
    assert_eq!(r.cad().out.bodies.len(), 2);
    crate::bodies::start(r.cad(), None);
    let d = r.cad().save_bodies.take().unwrap();
    crate::bodies::save(r.cad(), &d).unwrap();
    r.frame();
    r.build_frames();
    // The assembly is in front, with both bodies where they were.
    assert!(r.cad().in_assembly());
    assert_eq!(r.cad().out.bodies.len(), 2);
    let (vol, fixed) = (r.cad().out.volume, r.cad().asm.as_ref().unwrap().a.comps.iter().all(|c| c.fixed));
    assert!((vol - 1500.0).abs() < 1e-6 && fixed, "{vol}");
    // Again, it would overwrite the assembly.
    load(&mut r, "Block.mcpart");
    assert!(crate::bodies::save(r.cad(), &d).is_err());
    // The source changes: so does the assembly.
    if let Some(FeatureKind::Extrude { params, .. }) = doc.get_mut(boss).map(|f| &mut f.kind) {
        params.depth = 15.0;
    }
    std::fs::write(&source, doc.to_json()).unwrap();
    load(&mut r, "Block-Assembly.mcasm");
    let vol = r.cad().out.volume;
    let _ = std::fs::remove_dir_all(&dir);
    assert!((vol - 2500.0).abs() < 1e-6, "{vol}");
}

/// Letters, extruded.
fn letters_part(words: &[(&str, f64, f64)]) -> Document {
    let mut d = Document::new("Letters");
    let mut s = Sketch::new();
    for (t, x, y) in words {
        let p = s.add_point(DVec2::new(*x, *y));
        s.points[p].fixed = true;
        let e = s.add_entity(mendy_document::sketch::EntityKind::Point { p }, false);
        let mut t2 = mendy_document::text::SketchText::new(e);
        (t2.text, t2.resolved, t2.height) = (t.to_string(), t.to_string(), 12.0);
        s.texts.push(t2);
    }
    let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    d.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 4.0, ..Default::default() } });
    d
}

#[test] fn offset_outer_silhouette_of_letter_faces() {
    let mut r = Rig::new();
    r.cad().doc = letters_part(&[("Mendy", -20., 0.)]);
    r.cad().needs_rebuild = true;
    r.step();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    let tops: Vec<usize> = r.cad().out.faces.iter().enumerate().filter(|(_, f)| f.planar && f.normal.z > 0.9).map(|f| f.0).collect();
    assert_eq!(tops.len(), 5);
    let letters = r.cad().out.volume;
    r.front_sketch();
    r.tool(SketchTool::Offset);
    r.cad().offset_silhouette = true;
    r.cad().offset_dist = 2.0;
    // Click each letter, somewhere on it.
    for f in tops {
        let o = &r.cad().out;
        let edges: Vec<DVec3> = o.faces[f].edges.iter().flat_map(|e| o.edges[*e].fine.clone()).collect();
        let (lo, hi) = edges.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(a, b), p| (a.min(*p), b.max(*p)));
        let vi = r.0.resource::<ViewInfo>().clone();
        let mut spot = None;
        for i in 0..400 {
            let p = DVec3::new(lo.x + (hi.x - lo.x) * ((i % 20) as f64 + 0.5) / 20.0, lo.y + (hi.y - lo.y) * ((i / 20) as f64 + 0.5) / 20.0, 4.0);
            if crate::view::pick_face(r.cad(), &vi, vi.to_screen_d(p)).is_some_and(|x| x.0 == f) {
                spot = Some(p);
                break;
            }
        }
        let p = spot.unwrap();
        r.click(p.x, p.y, 4.0);
    }
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.offset_shapes.len(), 5);
    assert_eq!(r.lines(), 0, "nothing before OK");
    let sess = r.cad().sketch.clone().unwrap();
    let sk = r.cad().active_sketch().unwrap().clone();
    assert!(!crate::sketch_mode::offset_preview(r.cad(), &sk, &sess).is_empty());
    r.key(KeyCode::Enter);
    assert!(r.cad().status.contains("one outline"), "{}", r.cad().status);
    let n = r.lines();
    assert!((8..80).contains(&n), "{n}");
    assert_eq!(r.sk().state(), mendy_document::sketch::DefinitionState::FullyDefined);
    r.cad().undo();
    assert_eq!(r.lines(), 0, "one step");
    r.cad().redo();
    // The base: 3 mm up, joined with the letters.
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    r.step();
    commands::commit_pm(r.cad());
    r.step();
    let o = &r.cad().out;
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert!(o.volume > 10. * letters / 4.0 * 1.5, "{} {letters}", o.volume);
    let solids: std::collections::HashSet<usize> = o.faces.iter().map(|f| f.solid).collect();
    assert_eq!(solids.len(), 1, "one body");
}

#[test] fn offset_of_faces_and_text() {
    // Without the silhouette a face keeps its holes.
    let mut r = Rig::new();
    r.cad().doc = letters_part(&[("O", 0., 0.)]);
    r.cad().needs_rebuild = true;
    r.step();
    let f = r.cad().out.faces.iter().position(|f| f.planar && f.normal.z > 0.9).unwrap();
    r.front_sketch();
    r.tool(SketchTool::Offset);
    r.cad().offset_dist = 0.5;
    r.cad().sketch.as_mut().unwrap().ts.offset_shapes = vec![Sel::Face(f)];
    crate::sketch_mode::apply_tool(r.cad());
    let sk = r.sk().clone();
    let shape = mendy_document::silhouette::join(sk.live_entities().filter(|(_, e)| !matches!(e.kind, mendy_document::sketch::EntityKind::Point { .. })).map(|(i, _)| mendy_document::silhouette::sample(&sk, i)).collect());
    assert_eq!((shape.loops.len(), shape.open.len()), (2, 0));
    // Text in the sketch itself: a click on it picks it, a second one drops it.
    let mut r = Rig::new();
    r.cad().doc = letters_part(&[("ABC", 0., 0.)]);
    r.cad().doc.features.truncate(1);
    let id = r.cad().doc.features[0].id;
    commands::edit_sketch(r.cad(), id);
    r.step();
    r.tool(SketchTool::Offset);
    r.cad().offset_silhouette = true;
    r.cad().offset_dist = 1.5;
    r.click(10., 5., 0.);
    assert!(matches!(r.cad().sketch.as_ref().unwrap().ts.offset_shapes[..], [Sel::SkPoint(_)]));
    r.click(10., 5., 0.);
    assert!(!r.cad().sketch.as_ref().unwrap().ts.pending());
    r.click(10., 5., 0.);
    r.key(KeyCode::Escape);
    assert!(!r.cad().sketch.as_ref().unwrap().ts.pending());
    r.click(10., 5., 0.);
    let n = r.lines();
    r.key(KeyCode::Enter);
    assert!(r.lines() > n + 5 && r.cad().status.contains("one outline"), "{}", r.cad().status);
}

#[test] fn inches_are_shown_and_typed_but_mm_is_kept() {
    use crate::units::*;
    let mut r = Rig::new();
    r.block();
    r.cad().set_units(SYSTEMS[3].2);
    assert!(r.cad().dirty_file && r.cad().units().length == Length::Inch);
    assert_eq!((crate::scene::fmt_mm(25.4), crate::units::len(12.7)), ("1".into(), "0.5 in".into()));
    // A dimension opens in inches, exactly, and is typed in inches or others.
    let id = r.cad().doc.features[0].id;
    commands::edit_sketch(r.cad(), id);
    r.step();
    let c = r.sk().live_constraints().find(|c| c.1.kind.display_value().is_some()).unwrap().0;
    let old = r.sk().constraints[c].kind.display_value().unwrap();
    sketch_mode::open_modify(r.cad(), c);
    let text = r.cad().sketch.as_ref().unwrap().modify.clone().unwrap().1;
    assert!((crate::units::parse(&text).unwrap() - old).abs() < 1e-6 && text != format!("{old}"), "{text}");
    assert!((crate::units::parse("2").unwrap() - 50.8).abs() < 1e-9 && (crate::units::parse("30mm").unwrap() - 30.0).abs() < 1e-9);
    // Angles have no length unit.
    assert_eq!(crate::scene::fmt_dim(&mendy_document::sketch::Constraint::Angle { l1: 0, l2: 1, value: 0.5, flip: false }, 28.65), "28.65°");
    // In the file, with the part; old files are in mm.
    let text = r.cad().doc.to_json();
    assert_eq!(Document::from_json(&text).unwrap().units.system(), "IPS");
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v.as_object_mut().unwrap().remove("units");
    assert_eq!(Document::from_json(&v.to_string()).unwrap().units.system(), "MMGS");
    set_now(Units::default());
}

#[test] fn foreign_files() {
    use crate::import_ui::open;
    let mut r = Rig::new();
    r.block();
    let before = r.cad().doc.clone();
    let o = r.0.non_send::<KernelRes>();
    let mut step = vec![];
    o.0.write_step(&mut step).unwrap();
    // What does not work leaves everything as it was.
    for (n, b) in [("a.step", &b"nothing"[..]), ("a.dxf", b"x"), ("a.stl", b""), ("a.sldprt", b"x"), ("a.IPT", b"x"), ("a.igs", b"x")] {
        assert!(open(r.cad(), n, None, Ok(b.to_vec())).is_err(), "{n}");
        assert!(r.cad().doc == before, "{n}");
    }
    assert!(r.cad().notice.as_ref().unwrap().text.contains("STEP"));
    r.cad().notice = None;
    let e = open(r.cad(), "b.sldprt", None, Ok(vec![])).unwrap_err();
    assert!(e.contains("SolidWorks"), "{e}");
    r.cad().notice = None;
    // STEP is a body that can be worked on, without a file yet.
    let told = open(r.cad(), "My Block.STEP", None, Ok(step)).unwrap();
    assert!(told.contains("1 solid body"), "{told}");
    r.step();
    let c = r.cad();
    assert_eq!((c.doc.name.as_str(), c.path.is_none(), c.dirty_file), ("My Block", true, true));
    r.vol(8000.);
    r.click(5., 3., 10.);
    assert!(matches!(r.cad().selection[..], [Sel::Face(_)]));
    // DXF is a sketch, which can be extruded.
    let dxf = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n70\n1\n10\n0\n20\n0\n10\n30\n20\n0\n10\n30\n20\n20\n10\n0\n20\n20\n0\nCIRCLE\n10\n15\n20\n10\n40\n5\n0\nENDSEC\n0\nEOF\n";
    let told = open(r.cad(), "/x/plan.dxf", None, Ok(dxf.into())).unwrap();
    assert!(told.contains("5 lines and curves"), "{told}");
    let id = r.cad().doc.features[0].id;
    r.cad().selection = vec![Sel::Feature(id)];
    r.extrude();
    r.vol(10. * (600. - PI * 25.));
    // A dialog that is open, and a chat being written, outlive the document.
    r.cad().ai_text = "x".into();
    commands::reset_doc(r.cad());
    assert_eq!(r.cad().ai_text, "x");
}

#[test] fn drawings_are_in_the_units_of_the_part() {
    use crate::units::*;
    let mut r = Rig::new();
    r.block();
    r.cad().set_units(SYSTEMS[3].2);
    crate::drawing::make(r.cad());
    let text = |r: &mut Rig| -> String {
        let k = r.0.remove_non_send::<KernelRes>().unwrap();
        crate::drawing::put_dimensions(r.cad(), &k.0);
        let page = crate::drawing::front_page(r.cad(), &k.0).unwrap();
        r.0.insert_non_send(k);
        page.prims.iter().filter_map(|p| if let mendy_document::plot::Prim::Text { text, .. } = p { Some(text.clone()) } else { None }).collect::<Vec<_>>().join("|")
    };
    let t = text(&mut r);
    assert!(t.contains("DIMENSIONS ARE IN INCHES") && t.contains("|1.575|"), "{t}");
    r.cad().set_units(Units::default());
    let t = text(&mut r);
    assert!(t.contains("DIMENSIONS ARE IN MILLIMETERS") && t.contains("|40|"), "{t}");
}

#[test] fn trim_in_five_ways() {
    use crate::state::TrimMode as T;
    let mut r = Rig::new();
    let start = |r: &mut Rig, m: T| {
        r.cad().sketch = None;
        commands::reset_doc(r.cad());
        r.front_sketch();
        for (a, b) in [((-20., 0.), (20., 0.)), ((-8., -10.), (-8., 11.)), ((8., -10.), (8., 11.))] {
            r.tool(SketchTool::Line);
            r.click(a.0, a.1, 0.);
            r.click(b.0, b.1, 0.);
            r.key(KeyCode::Escape);
        }
        r.tool(SketchTool::Trim);
        r.cad().trim_mode = m;
    };
    let gone = |r: &mut Rig, x: f64, y: f64| {
        let s = r.sk();
        !s.live_entities().any(|(e, _)| s.distance_to_entity(e, DVec2::new(x, y)) < 0.3)
    };
    start(&mut r, T::Closest);
    r.click(0., 0., 0.);
    assert!(gone(&mut r, 0., 0.) && !gone(&mut r, 15., 0.) && !gone(&mut r, -15., 0.));
    start(&mut r, T::Inside);
    r.click(-8., 6., 0.);
    r.click(8., 6., 0.);
    assert_eq!(r.cad().selection.len(), 2);
    r.click(15., 0., 0.);
    assert!(gone(&mut r, 0., 0.) && !gone(&mut r, 15., 0.));
    start(&mut r, T::Outside);
    r.click(-8., 6., 0.);
    r.click(8., 6., 0.);
    r.click(0., 0., 0.);
    assert!(!gone(&mut r, 0., 0.) && gone(&mut r, 15., 0.) && gone(&mut r, -15., 0.));
    // Escape drops the boundaries, not the tool.
    r.key(KeyCode::Escape);
    let s = r.cad().sketch.as_ref().unwrap();
    assert!(s.ts.trim_bounds.is_empty() && s.tool == SketchTool::Trim);
    start(&mut r, T::Corner);
    r.click(-15., 0., 0.);
    r.click(8., 6., 0.);
    assert!(!gone(&mut r, 8., 6.) && gone(&mut r, 8., -6.) && gone(&mut r, 15., 0.) && !gone(&mut r, 0., 0.));
    // Dragged across two at once, and taken back as one step.
    start(&mut r, T::Power);
    r.drag(DVec3::new(-12., 6., 0.), DVec3::new(12., 6., 0.));
    assert!(gone(&mut r, -8., 6.) && gone(&mut r, 8., 6.) && !gone(&mut r, 8., -6.) && !gone(&mut r, 0., 0.));
    r.cad().undo();
    assert!(!gone(&mut r, -8., 6.) && !gone(&mut r, 8., 6.));
    start(&mut r, T::Power);
    r.click(0., 0., 0.);
    assert!(gone(&mut r, 0., 0.) && !gone(&mut r, 15., 0.));
}

#[test] fn appearances_of_faces_bodies_and_the_part() {
    use crate::looks_ui::{self as l, Level};
    use mendy_document::looks::*;
    let mut r = Rig::new();
    r.block();
    r.click(5., 3., 10.);
    let Some(Sel::Face(f)) = r.cad().selection.first().copied() else { panic!() };
    let undo = r.cad().undo.len();
    let edit = |r: &mut Rig, level: Level, name: &str| {
        l::start_look(r.cad(), level);
        if let Some(l::Edit::Look { a, .. }) = r.cad().look_edit.as_deref_mut() {
            *a = find(name).unwrap();
        }
        l::apply(r.cad());
        crate::looks::resolve(r.cad());
    };
    // Shown at once, but only there once it is OK.
    edit(&mut r, Level::Face, "polished brass");
    assert_eq!(r.cad().looks.of(f).unwrap().name, "polished brass");
    assert_eq!(r.cad().looks.face.iter().filter(|x| **x > 0).count(), 1);
    l::cancel(r.cad());
    crate::looks::resolve(r.cad());
    assert!(r.cad().looks.of(f).is_none() && r.cad().doc.paints.is_empty() && r.cad().undo.len() == undo);
    edit(&mut r, Level::Face, "polished brass");
    l::finish(r.cad());
    assert_eq!(r.cad().undo.len(), undo + 1);
    // Painted once more, it is replaced; a body is weaker, the part weakest.
    for (level, name) in [(Level::Face, "chrome"), (Level::Body, "matte rubber"), (Level::Part, "oak")] {
        r.cad().selection = vec![Sel::Face(f)];
        edit(&mut r, level, name);
        l::finish(r.cad());
    }
    assert_eq!((r.cad().doc.paints.len(), r.cad().doc.look.as_ref().unwrap().name.as_str()), (2, "oak"));
    let names: Vec<String> = (0..6).map(|i| r.cad().looks.of(i).unwrap().name.clone()).collect();
    assert_eq!(names.iter().filter(|n| *n == "matte rubber").count(), 5, "{names:?}");
    assert_eq!(names[f], "chrome");
    // Found again after a rebuild, and kept in the file.
    let text = r.cad().doc.to_json();
    let doc = Document::from_json(&text).unwrap();
    assert!(doc == r.cad().doc);
    r.cad().needs_rebuild = true;
    r.step();
    crate::looks::resolve(r.cad());
    assert_eq!(r.cad().looks.of(f).unwrap().name, "chrome");
    r.cad().undo();
    assert!(r.cad().doc.look.is_none());
    // Old files have none of this.
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    for k in ["look", "paints", "scene", "decals"] {
        v.as_object_mut().unwrap().remove(k);
    }
    assert!(Document::from_json(&v.to_string()).unwrap().paints.is_empty());
}

#[test] fn appearance_dropped_on_face_body_or_part() {
    use crate::looks_ui::{Dropped, Level, dropped_on};
    use mendy_document::looks::find;
    let mut r = Rig::new();
    r.block();
    r.click(5., 3., 10.);
    let Some(Sel::Face(f)) = r.cad().selection.first().copied() else { panic!() };
    let drop = |r: &mut Rig, name: &str, level: Level| {
        dropped_on(r.cad(), &Dropped { look: find(name).unwrap(), face: f, at: Default::default() }, level);
        crate::looks::resolve(r.cad());
    };
    let undo = r.cad().undo.len();
    drop(&mut r, "chrome", Level::Face);
    assert_eq!(r.cad().looks.of(f).unwrap().name, "chrome");
    assert_eq!(r.cad().looks.face.iter().filter(|x| **x > 0).count(), 1);
    drop(&mut r, "matte rubber", Level::Body);
    drop(&mut r, "oak", Level::Part);
    // One step each; the face stays stronger than the body and the part.
    assert_eq!(r.cad().undo.len(), undo + 3);
    assert_eq!(r.cad().looks.of(f).unwrap().name, "chrome");
    assert_eq!(r.cad().looks.of((f + 1) % 6).unwrap().name, "matte rubber");
    assert_eq!(r.cad().doc.look.as_ref().unwrap().name, "oak");
    r.cad().undo();
    assert!(r.cad().doc.look.is_none());
}

#[test] fn appearance_dropped_on_a_part_of_an_assembly() {
    use crate::looks_ui::{Dropped, Level, dropped_on};
    use mendy_document::looks::find;
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.insert_block();
    r.insert_block();
    let part = r.cad().asm.as_ref().unwrap().a.comps[0].part;
    assert_eq!(r.cad().asm.as_ref().unwrap().a.comps[1].part, part);
    let built = r.cad().asm.as_ref().unwrap().built(part).unwrap();
    let faces = r.cad().out.faces.len() / 2;
    let drop = |r: &mut Rig, name: &str, level: Level| {
        dropped_on(r.cad(), &Dropped { look: find(name).unwrap(), face: 2, at: Default::default() }, level);
        r.step();
        crate::looks::resolve(r.cad());
    };
    drop(&mut r, "chrome", Level::Face);
    // In the part: on that face of both of its components.
    let asm = r.cad().asm.as_ref().unwrap();
    assert_eq!(asm.a.slot(part).unwrap().doc.paints.len(), 1);
    assert!(asm.a.slot(part).unwrap().dirty && r.cad().dirty_file);
    assert_eq!(r.cad().looks.of(2).unwrap().name, "chrome");
    assert_eq!(r.cad().looks.of(faces + 2).unwrap().name, "chrome");
    assert!(r.cad().looks.of(3).is_none());
    // Not built again for it.
    assert!(std::sync::Arc::ptr_eq(&built, &r.cad().asm.as_ref().unwrap().built(part).unwrap()));
    drop(&mut r, "oak", Level::Part);
    assert_eq!(r.cad().looks.of(3).unwrap().name, "oak");
    assert_eq!(r.cad().looks.of(2).unwrap().name, "chrome");
    // Undone, nor built again then.
    r.cad().undo();
    r.step();
    crate::looks::resolve(r.cad());
    assert!(r.cad().looks.of(3).is_none());
    assert!(std::sync::Arc::ptr_eq(&built, &r.cad().asm.as_ref().unwrap().built(part).unwrap()));
}

/// A feature deleted: what is above stays as it was, what broke below is
/// not moved elsewhere, and the bar goes right under the first that broke.
#[test] fn entities_that_lost_their_edge_are_known_and_features_move() {
    let mut r = Rig::new();
    r.cad().doc = block_part();
    r.cad().needs_rebuild = true;
    r.step();
    let plane = r.cad().doc.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Top), offset: 30.0, flip: false });
    // A line that follows an edge there is none of, with a dimension to it,
    // and one of its own.
    let mut s = Sketch::new();
    let p: Vec<_> = [(0.0, 0.0), (5.0, 0.0), (1.0, 9.0), (6.0, 9.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    let gone = s.add_line(p[0], p[1], false);
    let own = s.add_line(p[2], p[3], false);
    s.entities[gone].converted = Some(mendy_document::EdgeRef { mid: DVec3::splat(500.0), a: DVec3::splat(499.0), b: DVec3::splat(501.0) });
    s.add_constraint(Constraint::PointLineDistance { p: p[2], line: gone, value: 9.0 }, DVec2::new(3.0, 5.0));
    s.add_constraint(Constraint::Horizontal(own), DVec2::ZERO);
    let id = r.cad().doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: s });
    r.cad().needs_rebuild = true;
    r.step();
    assert!(r.cad().out.errors.contains_key(&id));
    assert_eq!(r.cad().lost[&id], [gone]);
    let sk = r.cad().doc.sketch(id).unwrap().clone();
    let red: Vec<bool> = sk.live_constraints().map(|(_, c)| crate::scene::on_lost(&sk, &[gone], &c.kind)).collect();
    assert_eq!(red, [true, false]);
    // Moved above the plane: one step, which Undo takes back; no rolling back.
    let order = |r: &mut Rig| r.cad().doc.features.iter().map(|f| f.id).collect::<Vec<_>>();
    let was = order(&mut r);
    assert!(crate::commands::move_features(r.cad(), &[id], Some(plane)));
    r.step();
    assert_eq!(order(&mut r), [was[0], was[1], id, plane]);
    assert_eq!(r.cad().doc.rollback, None);
    assert_eq!(r.cad().lost[&id], [gone]);
    // A sketch on the top of the block stays after the block.
    let top = r.cad().out.faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap().face_ref();
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::new(2.0, 2.0));
    s.add_entity(EntityKind::Circle { center: c, radius: 1.0 }, false);
    let on = r.cad().doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top), sketch: s });
    r.cad().needs_rebuild = true;
    r.step();
    let steps = r.cad().undo.len();
    assert!(crate::commands::move_features(r.cad(), &[on], Some(was[0])));
    r.step();
    r.step();
    assert_eq!((order(&mut r), r.cad().undo.len()), (vec![was[0], was[1], id, plane, on], steps));
    assert!(r.cad().status.contains("Not moved"), "{}", r.cad().status);
    assert!(!r.cad().out.errors.contains_key(&on) && !r.cad().needs_rebuild);
    r.cad().doc.features.pop();
    // Not above what a feature is made of.
    assert!(!crate::commands::move_features(r.cad(), &[was[0]], None));
    assert!(r.cad().status.contains("is built on"));
    assert_eq!(order(&mut r), [was[0], was[1], id, plane]);
    r.cad().undo();
    r.step();
    assert_eq!(order(&mut r), was);
}

#[test] fn delete_rolls_back_to_what_broke() {
    let mut r = Rig::new();
    let mut d = block_part();
    let mut s = Sketch::new();
    let p: Vec<_> = [(2.0, 2.0), (12.0, 2.0), (12.0, 8.0), (2.0, 8.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let s2 = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    let e2 = d.add_feature(FeatureKind::Extrude { sketch: s2, cut: false, params: ExtrudeParams { depth: 12.0, ..Default::default() } });
    r.cad().doc = d;
    r.cad().needs_rebuild = true;
    r.step();
    // A sketch on the top of the second extrude, and a cut from it.
    let top = r.cad().out.faces.iter().find(|f| f.planar && f.normal.z > 0.9 && f.center.z > 11.0).unwrap().face_ref();
    let mut s = Sketch::new();
    let p: Vec<_> = [(4.0, 4.0), (6.0, 4.0), (6.0, 6.0), (4.0, 6.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let s3 = r.cad().doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top), sketch: s });
    let e3 = r.cad().doc.add_feature(FeatureKind::Extrude { sketch: s3, cut: true, params: ExtrudeParams { depth: 2.0, ..Default::default() } });
    r.cad().doc.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Top), offset: 3.0, flip: false });
    r.cad().needs_rebuild = true;
    r.step();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    let above = r.cad().doc.features[..2].to_vec();
    let s1 = r.cad().doc.features[0].id;
    let frame = r.cad().out.frames[&s1];
    let names = crate::commands::delete_features(r.cad(), &[e2]);
    assert_eq!(names, vec!["Sketch2".to_string(), "Boss-Extrude2".to_string()]);
    r.step();
    assert_eq!(r.cad().doc.features[..2], above[..]);
    assert_eq!(r.cad().out.frames[&s1], frame);
    // The sketch lost its face: an error there, and the bar right under it.
    assert!(r.cad().out.errors.contains_key(&s3), "{:?}", r.cad().out.errors);
    // Right under the cut made of it, where the tree shows the sketch.
    let at = r.cad().doc.index_of(e3).map(|i| i + 1);
    assert_eq!(r.cad().doc.rollback, at);
    // Rebuilt again, it stays lost; Edit Sketch Plane puts it on the block.
    r.cad().needs_rebuild = true;
    r.step();
    assert!(r.cad().out.errors.contains_key(&s3));
    let block = r.cad().out.faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap().face_ref();
    crate::commands::start_replane(r.cad(), s3);
    crate::commands::plane_picked(r.cad(), PlaneRef::Face(block));
    r.cad().doc.rollback = None;
    r.cad().needs_rebuild = true;
    r.step();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    assert!((r.cad().out.frames[&s3].origin.z - 5.0).abs() < 1e-6);
    r.cad().undo();
    r.cad().undo();
    r.step();
    assert!(r.cad().out.errors.is_empty() && r.cad().doc.rollback.is_none());
}

/// An STL traced over (Convert Entities, Extrude without Merge result): it can
/// go, as a body or with its feature, and what was drawn on it stays (issue 37).
#[test] fn a_traced_mesh_can_go() {
    let mut r = Rig::new();
    // A box of 40 x 20 x 10, as triangles.
    let p = |i: usize| [if i & 1 > 0 { 20 } else { -20 }, if i & 2 > 0 { 10 } else { -10 }, if i & 4 > 0 { 10 } else { 0 }];
    let mut stl = "solid box\n".to_string();
    for q in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]] {
        for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            stl += "facet normal 0 0 0\nouter loop\n";
            for v in t.map(p) {
                stl += &format!("vertex {} {} {}\n", v[0], v[1], v[2]);
            }
            stl += "endloop\nendfacet\n";
        }
    }
    stl += "endsolid\n";
    crate::import_ui::open(r.cad(), "box.stl", None, Ok(stl.into_bytes())).unwrap();
    // (Built at once, not in pieces between frames.)
    r.cad().opening = false;
    r.step();
    { let c = r.cad(); assert_eq!(c.out.bodies.len(), 1, "{:?} {:?}", c.status, c.out.errors); }
    r.vol(8000.);
    r.sketch_on_top_face();
    r.tool(SketchTool::Convert);
    r.click(5., 3., 10.);
    r.key(KeyCode::Enter);
    assert_eq!(r.lines(), 4);
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    r.step();
    let Some(FeatureKind::Extrude { params, .. }) = r.cad().pm.as_mut().map(|p| &mut p.draft) else { panic!() };
    (params.merge, params.depth) = (false, 5.0);
    commands::commit_pm(r.cad());
    r.step();
    r.vol(12000.);
    assert_eq!(r.cad().out.bodies.len(), 2, "not merged");
    let names: Vec<String> = r.cad().doc.features.iter().map(|f| f.name.clone()).collect();
    let [mesh, sketch, boss] = [0, 1, 2].map(|i| r.cad().doc.features[i].id);

    // The body of the mesh selected, and Delete: Delete/Keep Body.
    let b = r.cad().out.bodies.iter().position(|b| (b.volume - 8000.).abs() < 1.).unwrap();
    r.cad().selection = vec![Sel::Body(b)];
    crate::ui::delete_selected_features(r.cad());
    r.step();
    commands::commit_pm(r.cad());
    r.step();
    r.vol(4000.);
    assert_eq!((r.cad().doc.features.len(), r.cad().out.bodies.len()), (4, 1));
    r.cad().undo();
    r.step();
    r.vol(12000.);

    // Its feature deleted, as Confirm Delete has it.
    let gone = commands::delete_features_with(r.cad(), &[mesh], false, true);
    assert_eq!(gone, names[..1]);
    r.step();
    let depth = |r: &mut Rig, v: f64| {
        let o = &r.cad().out;
        assert!((o.volume - v).abs() < 0.01 && o.bodies.len() == 1 && o.errors.len() == 1 && o.errors[&sketch].contains("Edit Sketch Plane"), "{} {:?}", o.volume, o.errors);
        assert!(o.bbox.unwrap().0.z > 9.99 && r.cad().doc.rollback.is_none());
    };
    depth(&mut r, 4000.);
    // Edited meanwhile, saved and opened: still where it was.
    if let Some(FeatureKind::Extrude { params, .. }) = r.cad().doc.get_mut(boss).map(|f| &mut f.kind) {
        params.depth = 10.0;
    }
    let json = r.cad().doc.to_json();
    r.cad().doc = Document::from_json(&json).unwrap();
    r.cad().needs_rebuild = true;
    r.step();
    depth(&mut r, 8000.);
    // On another plane, it is right again.
    commands::start_replane(r.cad(), sketch);
    commands::plane_picked(r.cad(), PlaneRef::Std(StdPlane::Front));
    r.step();
    assert!(r.cad().doc.sketch(sketch).is_some_and(|s| !s.plane_lost && s.last_plane.is_none()));
    assert!(r.cad().out.bbox.unwrap().0.z.abs() < 1e-6);
}

/// Render Tools: the part as the renderer sees it, with its appearance, in
/// front of the viewport's background.
#[test] fn rendered_with_its_appearance() {
    let mut r = Rig::new();
    r.block();
    r.cad().doc.look = mendy_document::looks::find("red high gloss plastic");
    r.cad().doc.color = r.cad().doc.look.as_ref().unwrap().color;
    crate::looks::resolve(r.cad());
    let mut vi = r.0.resource::<ViewInfo>().clone();
    vi.rot = Quat::from_rotation_x(-0.5) * Quat::from_rotation_y(0.6);
    let (w, h) = (100, 80);
    let world = crate::photo::world(r.cad(), &vi, (w, h), true);
    assert_eq!(world.stats().0, r.cad().out.mesh.indices.len() / 3);
    let mut color = vec![glam::Vec3::ZERO; w * h];
    let mut aux = vec![mendy_photo::Aux::default(); w * h];
    for pass in 0..4 {
        world.pass(pass, 0..h, &mut color, &mut aux);
    }
    let avg: Vec<glam::Vec3> = color.iter().map(|c| *c / 4.0).collect();
    let px = mendy_photo::to_rgba(&mendy_photo::denoise(&avg, &aux, w, h, 1.0), 1.0);
    // The middle is the red part, a corner the light background.
    let at = |x: usize, y: usize| &px[(y * w + x) * 4..][..3];
    let (mid, corner) = (at(50, 40), at(2, 2));
    assert!(mid[0] > 120 && mid[1] < 60, "{mid:?}");
    assert!(corner.iter().all(|c| *c > 150), "{corner:?}");
}

#[test] fn decals_cover_their_place() {
    use crate::looks::{decal_frame, decal_mesh};
    let mut r = Rig::new();
    r.block();
    let f = r.cad().out.faces.iter().position(|f| f.planar && f.normal.z > 0.9).unwrap();
    let at = DVec3::new(5., 2., 10.);
    let px: Vec<u8> = (0..8 * 4).flat_map(|i| [i as u8 * 7, 10, 200, if i % 2 == 0 { 255 } else { 0 }]).collect();
    let png = mendy_document::import::png(8, 4, &px);
    let id = crate::looks_ui::add_decal(r.cad(), "logo", &png, f, at).unwrap();
    let d = r.cad().doc.decals[0].clone();
    assert!((d.id, (d.width / d.height - 2.0).abs() < 1e-9) == (id, true));
    let (back, size) = crate::home::decode(&d.image.unpack().unwrap()).unwrap();
    assert_eq!((size, back.len()), ([8, 4], 128));
    assert!(crate::looks_ui::add_decal(r.cad(), "x", b"nothing", f, at).is_err());
    let span = |p: &[[f32; 3]], i: usize| p.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[i]), a.1.max(p[i])));
    let mut d = Decal2 { w: 10.0, h: 4.0, ..Default::default() }.of(d);
    let (p, _, uv) = decal_mesh(&r.cad().out, &d).unwrap();
    assert_eq!((span(&p, 0), span(&p, 1)), ((0.0, 10.0), (0.0, 4.0)));
    // Its right side is right, its top is up.
    let i = p.iter().position(|p| p[0] > 9.9 && p[1] > 3.9).unwrap();
    assert!(uv[i][0] > 0.99 && uv[i][1] < 0.01, "{:?}", uv[i]);
    // Beyond the edge of the face there is nothing of it; turned, it is upright.
    d.at = DVec3::new(19., 0., 10.);
    let (p, ..) = decal_mesh(&r.cad().out, &d).unwrap();
    assert!((span(&p, 0).1 - 20.0).abs() < 1e-4, "{:?}", span(&p, 0));
    (d.at, d.angle) = (DVec3::new(0., 0., 10.), 90.0);
    let (p, ..) = decal_mesh(&r.cad().out, &d).unwrap();
    assert!((span(&p, 0).1 - 2.0).abs() < 1e-4 && (span(&p, 1).1 - 5.0).abs() < 1e-4);
    // Around a cylinder: as long as it is wide.
    let mut r = Rig::new();
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::ZERO);
    s.add_entity(mendy_document::sketch::EntityKind::Circle { center: c, radius: 10.0 }, false);
    let id = r.cad().doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: s });
    r.cad().doc.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 30.0, ..Default::default() } });
    r.cad().needs_rebuild = true;
    r.step();
    let o = r.cad().out.clone();
    let side = o.faces.iter().position(|f| !f.planar).unwrap();
    // On all sides, also where its angle begins anew.
    for t in 0..12 {
        let a = t as f64 * PI / 6.0 + 0.1;
        let at = DVec3::new(10.0 * a.cos(), 15.0, 10.0 * a.sin());
        crate::looks_ui::add_decal(r.cad(), "label", &png, side, at).unwrap();
        let mut d = r.cad().doc.decals.last().unwrap().clone();
        (d.width, d.height) = (12.0, 8.0);
        let (p, n, uv) = decal_mesh(&o, &d).unwrap();
        assert!((span(&p, 1).0 - 11.0).abs() < 1e-3 && (span(&p, 1).1 - 19.0).abs() < 1e-3, "{:?}", span(&p, 1));
        let angles: Vec<f64> = p.iter().map(|p| { let d = (p[2] as f64).atan2(p[0] as f64) - a; (d + PI).rem_euclid(2.0 * PI) - PI }).collect();
        let wide = angles.iter().cloned().fold(f64::MIN, f64::max) - angles.iter().cloned().fold(f64::MAX, f64::min);
        assert!((wide - 1.2).abs() < 0.03, "{t}: {wide}");
        let (right, _, out) = decal_frame(&o.faces[side], at);
        assert!(out.dot(at - DVec3::Y * 15.0) > 9.9);
        for i in 0..p.len() {
            let q = Vec3::from(p[i]).as_dvec3();
            assert!(Vec3::from(n[i]).as_dvec3().dot(q - DVec3::Y * q.y) > 9.0);
            if (q - at).dot(right) > 4.0 { assert!(uv[i][0] > 0.6, "{t}: mirrored"); }
        }
    }
}

#[derive(Default)]
struct Decal2 { w: f64, h: f64 }
impl Decal2 {
    fn of(self, mut d: mendy_document::looks::Decal) -> mendy_document::looks::Decal { (d.width, d.height) = (self.w, self.h); d }
}

#[test] fn scenes_light_and_floor() {
    use mendy_document::looks::*;
    let mut r = Rig::new();
    r.block();
    let n = r.cad().undo.len();
    let night = scenes().into_iter().flat_map(|g| g.1).find(|s| s.name == "Night").unwrap();
    crate::looks::set_scene(r.cad(), night.clone());
    assert!(crate::looks::scene_of(r.cad()) == night && r.cad().undo.len() == n + 1);
    crate::looks::set_scene(r.cad(), Scene::default());
    assert!(r.cad().doc.scene.is_none());
    // A lamp is brighter than the sky around it.
    let day = Scene::default();
    let lamp = Vec3::from(day.lamps[0].0).normalize();
    assert!(crate::looks::sky(&day, lamp).x > crate::looks::sky(&day, -lamp).x + 1.0);
    // Dark below the model, not far from it.
    let (px, c) = crate::looks::shadow(&r.cad().out, |_| true, 64).unwrap();
    let a = |x: usize, y: usize| px[(y * 64 + x) * 4 + 3];
    assert!(a(32, 32) > 60 && a(0, 0) < 5 && a(63, 63) < 5 && c[0].y < -10.0, "{} {}", a(32, 32), c[0]);
    assert!(crate::looks::shadow(&r.cad().out, |_| false, 64).unwrap().0.chunks(4).all(|p| p[3] == 0));
    // The outline of a cylinder, from the side: two lines.
    let mut s = Sketch::new();
    let k = s.add_point(DVec2::ZERO);
    s.add_entity(mendy_document::sketch::EntityKind::Circle { center: k, radius: 10.0 }, false);
    r.cad().doc = Document::new("x");
    let id = r.cad().doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Top), sketch: s });
    r.cad().doc.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 30.0, ..Default::default() } });
    r.cad().needs_rebuild = true;
    r.step();
    let mut rims = crate::looks::Rims::default();
    rims.update(r.cad());
    let l: Vec<_> = rims.seen(r.cad(), -Vec3::Z, None, 0.0).collect();
    assert!(!l.is_empty() && l.iter().all(|(a, b)| a.x.abs() > 9.5 && b.x.abs() > 9.5), "{l:?}");
    assert!(l.iter().any(|x| x.0.x > 0.0) && l.iter().any(|x| x.0.x < 0.0));
    assert_eq!(rims.seen(r.cad(), -Vec3::Y, None, 0.0).count(), 0, "from above there is none");
}

#[test] fn questions_are_asked_in_the_window() {
    use crate::platform::Answer;
    use crate::prompt::{Next, answer};
    let mut r = Rig::new();
    r.block();
    r.cad().dirty_file = true;
    let doc = r.cad().doc.clone();
    commands::new_doc(r.cad());
    assert!(r.cad().prompt.is_some() && r.cad().doc == doc, "nothing happens before the answer");
    answer(r.cad(), Answer::Cancel);
    assert!(r.cad().prompt.is_none() && r.cad().doc == doc && r.cad().answers.is_empty());
    // Asked again the next time.
    commands::new_doc(r.cad());
    assert!(r.cad().prompt.is_some());
    answer(r.cad(), Answer::Discard);
    assert!(r.cad().prompt.is_none() && r.cad().doc.features.is_empty() && r.cad().answers.is_empty() && !r.cad().dirty_file);
    // Saved, if there is a file; then what was wanted is done.
    let dir = std::env::temp_dir().join(format!("mendy-prompt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = Rig::new();
    r.block();
    r.cad().path = Some(dir.join("a.mendy"));
    r.cad().dirty_file = true;
    commands::close_doc(r.cad());
    answer(r.cad(), Answer::Save);
    assert!(r.cad().home && dir.join("a.mendy").exists());
    crate::bodies::open_source(r.cad(), dir.join("a.mendy"));
    r.step();
    r.vol(8000.);
    // The drawing and the part each ask, one after the other; only then it quits.
    crate::drawing::make(r.cad());
    r.cad().dirty_file = true;
    assert!(!commands::confirm_discard(r.cad(), Next::Quit));
    let first = r.cad().prompt.clone().unwrap().name;
    answer(r.cad(), Answer::Discard);
    let second = r.cad().prompt.clone().unwrap().name;
    assert!(first.contains("drawing") && second == "a" && !r.cad().quit, "{first} {second}");
    answer(r.cad(), Answer::Discard);
    assert!(r.cad().quit && r.cad().prompt.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test] fn created_planes_can_be_hidden() {
    let mut r = Rig::new();
    r.block();
    let id = r.cad().doc.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Front), offset: 30.0, flip: false });
    r.cad().needs_rebuild = true;
    r.step();
    let seen = |r: &mut Rig| crate::view::visible_planes(r.cad(), false).iter().any(|p| p.0 == Sel::Feature(id));
    r.cad().hover = None;
    assert!(seen(&mut r));
    r.cad().show_ref_planes = false;
    assert!(!seen(&mut r));
    r.cad().selection = vec![Sel::Feature(id)];
    assert!(seen(&mut r), "a selected one shows");
}

/// A component dragged in a motion study gets a key; the model stays.
#[test]
fn motion_study_keys() {
    use mendy_document::motion::*;
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    r.insert_block();
    r.insert_block();
    let id = r.cad().asm.as_ref().unwrap().a.comps[1].id;
    crate::assembly::add_key(r.cad(), Target::Place(id), 2.0, Value::Pose(mendy_document::assembly::Pose { t: DVec3::new(30.0, 40.0, 0.0), ..Default::default() }));
    r.frame();
    crate::assembly::set_study(r.cad(), 4.0, 10.0);
    crate::assembly::calculate_now(r.cad()).unwrap();
    let at = |r: &mut Rig, t: f64| crate::assembly::places_at(r.cad(), t)[1].1.t;
    assert!(at(&mut r, 1.0).distance(DVec3::new(30.0, 20.0, 0.0)) < 1e-6);
    assert!(at(&mut r, 4.0).distance(DVec3::new(30.0, 40.0, 0.0)) < 1e-6);
    crate::assembly::show_time(r.cad(), 2.0);
    assert!(r.cad().out.bbox.unwrap().1.y > 49.9);
    assert!(r.pose(1).distance(DVec3::new(30.0, 0.0, 0.0)) < 1e-3);
    // A rebuild keeps showing that time, and it is what the kernel measures.
    r.cad().needs_rebuild = true;
    r.frame();
    assert!(r.cad().out.bbox.unwrap().1.y > 49.9);
    // Deleting the component deletes its keys.
    r.cad().selection = vec![crate::state::Sel::Comp(id)];
    crate::assembly::delete_selected(r.cad());
    r.frame();
    assert!(r.cad().asm.as_ref().unwrap().a.studies[0].keys.is_empty());
    r.cad().undo();
    r.frame();
    assert_eq!(r.cad().asm.as_ref().unwrap().a.studies[0].keys.len(), 1);
}

#[test]
fn bodies_keep_the_names_they_are_given() {
    let mut r = Rig::new();
    r.cad().doc = block_part();
    r.cad().needs_rebuild = true;
    r.step();
    assert_eq!(r.cad().body_name(0), "Boss-Extrude1");
    r.cad().rename_body(0, "  Base Plate ");
    assert_eq!(r.cad().body_name(0), "Base Plate");
    assert!(r.cad().dirty_file);
    // A deeper extrude is still the same body.
    let id = r.cad().doc.features[1].id;
    if let Some(FeatureKind::Extrude { params, .. }) = r.cad().doc.get_mut(id).map(|f| &mut f.kind) {
        params.depth = 8.0;
    }
    r.cad().needs_rebuild = true;
    r.step();
    assert!((r.cad().out.volume - 1600.0).abs() < 0.01, "{}", r.cad().out.volume);
    assert_eq!(r.cad().body_name(0), "Base Plate");
    // Saved and opened again.
    let doc = Document::from_json(&r.cad().doc.to_json()).unwrap();
    let mut again = Rig::new();
    again.cad().doc = doc;
    again.cad().needs_rebuild = true;
    again.step();
    assert_eq!(again.cad().body_name(0), "Base Plate");
    // Undo gives the old name back; an empty name, that of the feature.
    r.cad().undo();
    r.step();
    assert_eq!(r.cad().body_name(0), "Boss-Extrude1");
    r.cad().redo();
    r.step();
    assert_eq!(r.cad().body_name(0), "Base Plate");
    r.cad().rename_body(0, "");
    assert_eq!(r.cad().body_name(0), "Boss-Extrude1");
    assert!(r.cad().doc.body_names.is_empty());
}

/// Draw a PropertyManager, as the window would, a few frames, without a
/// screen. Returns what it draws, in words.
pub(crate) fn draw(cad: &mut Cad, f: fn(&mut bevy_egui::egui::Ui, &mut Cad)) -> String {
    let ctx = bevy_egui::egui::Context::default();
    let mut words = String::new();
    for _ in 0..3 {
        let mut out = ctx.run_ui(Default::default(), |ui| f(ui, cad));
        // No screen takes the font pictures.
        out.textures_delta.clear();
        words.clear();
        for s in out.shapes {
            if let bevy_egui::egui::epaint::Shape::Text(t) = s.shape {
                words += t.galley.text();
                words += "|";
            }
        }
    }
    words
}

/// Enter is OK in a PropertyManager, but not the Enter that opened it or the
/// one that ends typing a value.
#[test] fn enter_is_ok_in_a_property_manager() {
    use bevy_egui::egui;
    let mut r = Rig::new();
    r.cad().doc = block_part();
    r.cad().needs_rebuild = true;
    r.step();
    let id = r.cad().doc.features[1].id;
    crate::commands::edit_feature(r.cad(), id);
    r.step();
    r.step();
    assert!(r.cad().pm.is_some());
    let ctx = egui::Context::default();
    let enter = |pressed| egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
    let mut frame = |r: &mut Rig, events: Vec<egui::Event>, typing: bool| {
        let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            let id = egui::Id::new("a field");
            ui.memory_mut(|m| if typing { m.request_focus(id) } else { m.surrender_focus(id) });
            if r.cad().pm.is_some() {
                crate::ui::property_manager(ui, r.cad());
            }
        });
        out.textures_delta.clear();
        r.cad().pm.is_none() || r.cad().pm_ok_pending.is_some()
    };
    assert!(!frame(&mut r, vec![enter(true), enter(false)], false), "the Enter that opened it");
    assert!(!frame(&mut r, vec![], true));
    assert!(!frame(&mut r, vec![enter(true), enter(false)], false), "the Enter that ended typing");
    assert!(frame(&mut r, vec![enter(true), enter(false)], false));
    for _ in 0..3 {
        r.step();
    }
    assert!(r.cad().pm.is_none(), "{}", r.cad().status);
}

/// The parameters added after comparing with SolidCraft and SolidWorks: each
/// PropertyManager shows them, and what is set there builds.
#[test] fn new_feature_parameters_in_their_property_managers() {
    let mut r = Rig::new();
    r.block();
    let top_edge = |_: &mut Cad| EdgeRef { mid: DVec3::new(0., 10., 10.), a: DVec3::new(-20., 10., 10.), b: DVec3::new(20., 10., 10.) };
    // Chamfer: the three types.
    commands::start_command(r.cad(), CadCmd::Chamfer);
    let e = top_edge(r.cad());
    if let Some(FeatureKind::Chamfer { edges, .. }) = r.cad().pm.as_mut().map(|p| &mut p.draft) {
        edges.push(e);
    }
    let w = draw(r.cad(), crate::ui::property_manager);
    assert!(w.contains("Chamfer Type") && w.contains("Angle Distance"), "{w}");
    if let Some(FeatureKind::Chamfer { distance, more, .. }) = r.cad().pm.as_mut().map(|p| &mut p.draft) {
        *distance = 1.;
        // (As picking the type does: the 45 degrees are not a distance.)
        (more.kind, more.second) = (ChamferKind::DistanceDistance, 0.);
    }
    let w = draw(r.cad(), crate::ui::property_manager);
    assert!(w.contains("Distance 2") && w.contains("Flip direction"), "{w}");
    r.step();
    assert!(r.cad().pm.as_ref().unwrap().error.is_none(), "{:?}", r.cad().pm.as_ref().unwrap().error);
    commands::commit_pm(r.cad());
    r.step();
    // Distance 2 started as distance 1: an equal chamfer of 1.
    r.vol(8000. - 20.);
    // Fillet: Variable Size and Multiple Radius.
    r.cad().undo();
    r.step();
    commands::start_command(r.cad(), CadCmd::Fillet);
    let e = top_edge(r.cad());
    if let Some(FeatureKind::Fillet { edges, more, radius, .. }) = r.cad().pm.as_mut().map(|p| &mut p.draft) {
        edges.push(e);
        *radius = 1.;
        more.end_radius = Some(3.);
    }
    let w = draw(r.cad(), crate::ui::property_manager);
    assert!(w.contains("Variable Size") && w.contains("End radius") && w.contains("Multiple radius fillet"), "{w}");
    r.step_once();
    // A fillet's preview is worked out on another thread, with a bar in the panel.
    assert!(r.cad().previewing.is_some() && r.cad().lent);
    assert!(draw(r.cad(), crate::ui::property_manager).contains("Calculating the preview"));
    r.settle();
    assert!(r.cad().pm.as_ref().unwrap().error.is_none() && r.cad().preview_tool.is_some(), "no preview of the variable fillet");
    // Only the new faces are yellow, with their edges.
    assert!(!r.cad().preview_lines.is_empty());
    commands::cancel_pm(r.cad());
    r.step();
    // Revolve: Direction 2 and Thin Feature are there.
    commands::start_command(r.cad(), CadCmd::RevolveBoss);
    let w = draw(r.cad(), crate::ui::property_manager);
    assert!(w.contains("Direction 2") && w.contains("Thin Feature") && w.contains("Axis of Revolution"), "{w}");
    commands::cancel_pm(r.cad());
    // Patterns: Instances to Skip.
    for cmd in [CadCmd::LinearPattern, CadCmd::CircularPattern] {
        commands::start_command(r.cad(), cmd);
        let w = draw(r.cad(), crate::ui::property_manager);
        assert!(w.contains("Instances to Skip"), "{w}");
        commands::cancel_pm(r.cad());
    }
    // Hole Wizard: the Type tab first, with ISO sizes and fits.
    commands::start_command(r.cad(), CadCmd::HoleWizard);
    let w = draw(r.cad(), crate::ui::property_manager);
    assert!(w.contains("Positions") && w.contains("ISO") && w.contains("Fit") && w.contains("M6"), "{w}");
    commands::cancel_pm(r.cad());
    // Extrude, Offset From Surface.
    commands::start_command(r.cad(), CadCmd::ExtrudeCut);
    if let Some(FeatureKind::Extrude { params, .. }) = r.cad().pm.as_mut().map(|p| &mut p.draft) {
        params.end = EndCondition::OffsetFromSurface;
    }
    let w = draw(r.cad(), crate::ui::property_manager);
    assert!(w.contains("Offset From Surface") && w.contains("Reverse offset") && w.contains("Translate surface"), "{w}");
    commands::cancel_pm(r.cad());
    // Sketch patterns: directions, center and instances to skip.
    r.front_sketch();
    let l = { let s = r.cad().active_sketch_mut().unwrap(); let (a, b) = (s.add_point(DVec2::new(30., 0.)), s.add_point(DVec2::new(35., 0.))); s.add_line(a, b, false) };
    r.cad().selection = vec![Sel::SkEntity(l)];
    sketch_mode::start_xform(r.cad(), Xform::Linear);
    let w = draw(r.cad(), crate::ui::sketch_pm);
    assert!(w.contains("Direction 1") && w.contains("Direction 2") && w.contains("Instances to Skip") && w.contains("X-axis"), "{w}");
    r.cad().xform.dirs[0].count = 3;
    r.cad().xform.skip = vec![(1, 0)];
    sketch_mode::apply_xform(r.cad(), Xform::Linear);
    // The seed and one copy: the second instance was skipped.
    let lines = r.cad().active_sketch().unwrap().live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. })).count();
    assert!(lines >= 2);
    // The copy follows the seed: moved up by 7, it is still 2 spacings along.
    {
        let s = r.cad().active_sketch_mut().unwrap();
        assert_eq!(s.linked.len(), 1);
        let (a, b) = s.line_points(l).unwrap();
        s.points[a].pos.y += 7.0;
        s.points[b].pos.y += 7.0;
        s.solve();
        let copy = s.linked[0].entities[0];
        let (c, d) = s.line_points(copy).unwrap();
        assert!((s.p(c).y - 7.0).abs() < 1e-9 && (s.p(d).y - 7.0).abs() < 1e-9, "{} {}", s.p(c), s.p(d));
        assert!(s.p(c).x > s.p(a).x + 1.0, "the copy is along X");
        s.points[a].pos.y -= 7.0;
        s.points[b].pos.y -= 7.0;
        s.solve();
    }
    r.cad().selection = vec![Sel::SkEntity(l)];
    sketch_mode::start_xform(r.cad(), Xform::Circular);
    let w = draw(r.cad(), crate::ui::sketch_pm);
    // The radius shows as its value, by an icon.
    assert!(w.contains("Equal spacing") && w.contains("32.50") && w.contains("Arc Angle") && w.contains("Center X"), "{w}");
}


/// While a sketch is edited, the other sketches shown can be picked like
/// model edges: converted, and followed when they change.
#[test] fn other_sketches_can_be_converted_and_followed() {
    let mut r = Rig::new();
    r.front_sketch();
    let c = {
        let s = r.cad().active_sketch_mut().unwrap();
        let p = s.add_point(DVec2::new(10., 0.));
        s.add_entity(EntityKind::Circle { center: p, radius: 4. }, false)
    };
    commands::exit_sketch(r.cad(), true);
    r.step();
    let first = r.cad().doc.features[0].id;
    commands::start_sketch(r.cad(), PlaneRef::Std(StdPlane::Front), AfterSketch::None);
    r.step();
    assert!(r.cad().out.edges.iter().any(|e| e.solid == usize::MAX), "the first sketch is not offered");
    r.tool(SketchTool::Convert);
    r.click(14., 0., 0.);
    r.key(KeyCode::Enter);
    let converted = r.sk().live_entities().filter(|(_, e)| e.converted.is_some() && !matches!(e.kind, EntityKind::Point { .. })).count();
    assert!(converted >= 1, "nothing converted: {:?}", r.sk().live_entities().map(|e| e.1.kind).collect::<Vec<_>>());
    commands::exit_sketch(r.cad(), true);
    r.step();
    // Larger in the first sketch: the converted one follows.
    if let Some(EntityKind::Circle { radius, .. }) = r.cad().doc.sketch_mut(first).map(|s| &mut s.entities[c].kind) {
        *radius = 6.;
    }
    r.cad().needs_rebuild = true;
    r.step();
    let second = r.cad().doc.features[1].id;
    let sk = r.cad().doc.sketch(second).unwrap().clone();
    let far = sk.live_entities().filter(|(_, e)| e.converted.is_some()).flat_map(|(e, _)| mendy_document::sketch_ops::entity_samples(&sk, e)).map(|p| p.distance(DVec2::new(10., 0.))).fold(0.0f64, f64::max);
    assert!((far - 6.).abs() < 0.05, "the converted circle did not follow: {far}");
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
}

/// Circles on the Top plane and on a plane above it, then a sketch on the
/// Right plane that crosses them: guide curves start where the circles go
/// through the plane, follow them, and the loft takes them. A point drawn
/// free is held there by Pierce.
#[test] fn guide_curves_start_where_other_sketches_cross_the_plane() {
    let mut r = Rig::new();
    let circle = |r: &mut Rig, plane: PlaneRef, radius: f64| {
        commands::start_sketch(r.cad(), plane, AfterSketch::None);
        r.step();
        let s = r.cad().active_sketch_mut().unwrap();
        let center = s.add_point(DVec2::ZERO);
        s.add_entity(EntityKind::Circle { center, radius }, false);
        commands::exit_sketch(r.cad(), true);
        r.step();
        r.cad().doc.features.last().unwrap().id
    };
    let low = circle(&mut r, PlaneRef::Std(StdPlane::Top), 10.);
    let above = r.cad().doc.add_feature(FeatureKind::RefPlane { base: PlaneRef::Std(StdPlane::Top), offset: 30.0, flip: false });
    r.cad().needs_rebuild = true;
    r.step();
    let high = circle(&mut r, PlaneRef::Feature(above), 6.);
    let mut guides = vec![];
    for side in [1., -1.] {
        r.cad().selection.clear();
        commands::start_sketch(r.cad(), PlaneRef::Std(StdPlane::Right), AfterSketch::None);
        r.look(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        r.step();
        r.tool(SketchTool::Spline);
        r.click(0., 0., side * 10.);
        r.click(0., 15., side * 16.);
        r.click(0., 30., side * 6.);
        r.key(KeyCode::Escape);
        let sk = r.sk();
        let refs: Vec<_> = sk.live_entities().filter_map(|(_, e)| e.reference).collect();
        assert_eq!(refs.len(), 2, "{refs:?}");
        let ends: Vec<DVec2> = sk.splines[0].points.iter().map(|p| sk.p(*p)).collect();
        assert!(ends[0].distance(DVec2::new(-side * 10., 0.)) < 1e-6 && ends[2].distance(DVec2::new(-side * 6., 30.)) < 1e-6, "{ends:?}");
        commands::exit_sketch(r.cad(), true);
        r.step();
        guides.push(r.cad().doc.features.last().unwrap().id);
    }
    // The lower circle grows: the guides go with it.
    for e in &mut r.cad().doc.sketch_mut(low).unwrap().entities {
        if let EntityKind::Circle { radius, .. } = &mut e.kind {
            *radius = 12.;
        }
    }
    r.cad().needs_rebuild = true;
    r.step();
    for (g, side) in guides.iter().zip([1., -1.]) {
        let sk = r.cad().doc.sketch(*g).unwrap();
        let p = sk.p(sk.splines[0].points[0]);
        assert!(p.distance(DVec2::new(-side * 12., 0.)) < 1e-6, "the guide did not follow: {p:?}");
    }
    r.cad().doc.add_feature(FeatureKind::Loft { sketches: vec![low, high], cut: false, ruled: false, more: LoftMore { guides: guides.clone(), ..Default::default() } });
    r.cad().needs_rebuild = true;
    r.step();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    let far = r.cad().out.mesh.positions.iter().map(|p| p[2].abs()).fold(0f32, f32::max);
    assert!((far - 16.).abs() < 1.2, "the loft does not follow the guides: {far}");
    // A free point and the circle's edge: Pierce.
    commands::start_sketch(r.cad(), PlaneRef::Std(StdPlane::Right), AfterSketch::None);
    r.step();
    let p = r.cad().active_sketch_mut().unwrap().add_point(DVec2::new(8., 3.));
    let i = r.cad().out.edges.iter().position(|e| e.fine.len() > 4 && e.fine.iter().all(|p| p.y.abs() < 1e-6)).unwrap();
    let edge = r.cad().out.edges[i].edge_ref();
    let frame = r.cad().sketch.as_ref().unwrap().frame;
    let fine = r.cad().out.edges[i].fine.clone();
    let mendy_document::sketch_ops::RefHit::Entity(e) = mendy_document::sketch_ops::add_reference(r.cad().active_sketch_mut().unwrap(), EdgeSpot::Edge, edge, &fine, &frame).unwrap() else { panic!() };
    let at = sketch_mode::pierce_of(r.cad(), &[Sel::SkPoint(p), Sel::SkEntity(e)]).expect("Pierce is not offered");
    sketch_mode::add_pierce(r.cad(), at);
    assert!((r.sk().p(p).x.abs() - 12.).abs() < 1e-6 && r.sk().p(p).y.abs() < 1e-6, "{:?} {}", r.sk().p(p), r.cad().status);
}

/// Convert Entities on a face, then the sketch copied into a new part (as a
/// STEP part is traced): pasted with no links, on the plane picked there.
/// On Edge deleted, or Break External Links, frees converted geometry in
/// place.
#[test] fn converted_sketch_pasted_into_a_new_part_and_unlinked() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.tool(SketchTool::Convert);
    for (x, y) in [(0., 10.), (0., -10.), (20., 0.), (-20., 0.)] {
        r.click(x, y, 10.);
    }
    r.key(KeyCode::Enter);
    let linked = |s: &Sketch| s.live_entities().filter(|(_, e)| e.converted.is_some() && matches!(e.kind, EntityKind::Line { .. })).count();
    assert_eq!(linked(r.sk()), 4, "{:?}", r.sk().live_entities().map(|e| e.1.kind).collect::<Vec<_>>());
    // On Edge deleted on one line: it stays where it was.
    let one = r.sk().live_entities().find(|(_, e)| e.converted.is_some() && matches!(e.kind, EntityKind::Line { .. })).unwrap().0;
    let before = mendy_document::sketch_ops::entity_samples(r.sk(), one);
    {
        let s = r.cad().active_sketch_mut().unwrap();
        assert!(mendy_document::sketch_ops::unlink(s, one));
        s.solve();
    }
    assert_eq!(linked(r.sk()), 3);
    assert_eq!(mendy_document::sketch_ops::entity_samples(r.sk(), one), before);
    commands::exit_sketch(r.cad(), true);
    r.step();
    let traced = r.cad().doc.features.last().unwrap().id;
    // Copied, a new part, pasted: on a face of the other part, it needs a plane here.
    r.cad().selection = vec![Sel::Feature(traced)];
    commands::copy_features(r.cad());
    r.cad().home = false;
    commands::new_doc(r.cad());
    r.step();
    assert!(r.cad().doc.features.is_empty() && !r.cad().clip_features.is_empty(), "the clipboard is lost with the new part: {} features, {} copied, tabs {}, status {}", r.cad().doc.features.len(), r.cad().clip_features.len(), r.cad().tabs.len(), r.cad().status);
    commands::paste_features(r.cad());
    // With none selected: on the Front Plane, and that is said.
    assert!(r.cad().doc.features.len() == 1 && r.cad().status.contains("on the Front Plane"), "{}", r.cad().status);
    r.cad().undo();
    r.step();
    r.cad().selection = vec![Sel::Plane(StdPlane::Front)];
    commands::paste_features(r.cad());
    r.step();
    let id = r.cad().doc.features[0].id;
    let sk = r.cad().doc.sketch(id).unwrap().clone();
    assert_eq!(sk.live_entities().filter(|(_, e)| e.converted.is_some() || e.reference.is_some()).count(), 0, "links pasted along");
    assert_eq!(sk.live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. })).count(), 4);
    r.cad().selection = vec![Sel::Feature(id)];
    r.extrude();
    r.vol(8000.);
    // Back in the first part: Break External Links on the traced sketch.
    crate::tabs::switch(r.cad(), 0);
    r.step();
    commands::break_links(r.cad(), traced);
    r.step();
    let sk = r.cad().doc.sketch(traced).unwrap();
    assert_eq!(sk.live_entities().filter(|(_, e)| e.converted.is_some()).count(), 0);
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
}

/// Lines traced by hand, copied within the open sketch and pasted into a new
/// part, into the same sketch and into another one (issue 51).
#[test] fn traced_entities_pasted_into_a_new_part() {
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.tool(SketchTool::Line);
    let corners = [(-6., -4.), (6., -4.), (6., 4.), (-6., 4.), (-6., -4.)];
    for (x, y) in corners {
        r.click(x, y, 10.);
    }
    r.key(KeyCode::Escape);
    r.key(KeyCode::Escape);
    let lines = |s: &Sketch| s.live_entities().filter(|(_, e)| e.reference.is_none() && matches!(e.kind, EntityKind::Line { .. })).map(|(i, _)| i).collect::<Vec<_>>();
    let four = lines(r.sk());
    assert_eq!(four.len(), 4);
    commands::copy_entities(r.cad());
    assert!(r.cad().clip_features.is_empty() && r.cad().status.contains("select"), "{}", r.cad().status);
    commands::select_entities(r.cad());
    assert_eq!(r.cad().selection, four.iter().map(|e| Sel::SkEntity(*e)).collect::<Vec<_>>());
    commands::copy_entities(r.cad());
    // Again into the same sketch: beside them, not on them.
    r.cad().cursor_sk = Some(DVec2::new(0., 20.));
    commands::paste_features(r.cad());
    assert_eq!(lines(r.sk()).len(), 8);
    let new = r.cad().selection.clone();
    assert_eq!(new.len(), 4);
    assert!(new.iter().all(|s| matches!(s, Sel::SkEntity(e) if r.sk().distance_to_entity(*e, DVec2::ZERO) > 10.)));
    // A new part, nothing selected: there they are, as a sketch. The part
    // they are from stays open, though its sketch was not left.
    r.cad().home = false;
    commands::new_doc(r.cad());
    r.step();
    assert_eq!((crate::tabs::count(r.cad()), r.cad().sketch.is_none()), (2, true));
    commands::paste_features(r.cad());
    r.step();
    let id = r.cad().doc.features.last().expect("nothing was pasted").id;
    assert_eq!(lines(r.cad().doc.sketch(id).unwrap()).len(), 4);
    r.cad().selection = vec![Sel::Feature(id)];
    r.extrude();
    r.vol(12. * 8. * 10.);
    crate::tabs::switch(r.cad(), 0);
    r.step();
    let last = r.cad().doc.features.last().unwrap().id;
    assert_eq!(lines(r.cad().doc.sketch(last).unwrap()).len(), 8);
}

/// A wooden cabinet of four drawers on slides, with knobs (1000 wide, 400
/// deep, 1000 high): parts, assembly and drawing, made the way a user or
/// the AI makes them, through the commands. Files go to DRAWER_OUT.
#[test]
#[ignore]
fn design_drawer_cabinet() {
    let out = std::env::var("DRAWER_OUT").unwrap_or_else(|_| std::env::temp_dir().join("drawer").to_string_lossy().into_owned());
    let _ = std::fs::create_dir_all(&out);
    let mut r = Rig::new();
    let step = |r: &mut Rig, tool: &str, args: serde_json::Value| -> serde_json::Value {
        let mut k = r.0.remove_non_send::<KernelRes>().unwrap();
        let v = crate::mcp::perform(r.cad(), &mut k.0, tool, &args);
        r.0.insert_non_send(k);
        let text: String = v["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join(" ");
        println!("{tool}: {}", text.chars().take(240).collect::<String>());
        assert!(v["isError"] != true, "{tool} {args}: {text}");
        r.step();
        serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text))
    };
    let path = |n: &str| format!("{out}/{n}");
    let vol = |r: &mut Rig| r.cad().out.volume;
    let face = |r: &mut Rig, n: DVec3, at: f64| r.cad().out.faces.iter().position(|f| f.planar && f.normal.dot(n) > 0.999 && (f.center.dot(n) - at).abs() < 1e-6).expect("face");

    // Cabinet: sides, top and bottom of 18 mm board, a 6 mm back.
    step(&mut r, "new_document", serde_json::json!({ "kind": "part", "discard_changes": true }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-500, 0], "width": 1000, "height": 1000 }, { "type": "rectangle", "corner": [-482, 18], "width": 964, "height": 964 }] }));
    step(&mut r, "extrude", serde_json::json!({ "sketch": "Sketch1", "depth": 400 }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-482, 18], "width": 964, "height": 964 }] }));
    step(&mut r, "extrude", serde_json::json!({ "sketch": "Sketch2", "depth": 6 }));
    let want = (1e6 - 964.0 * 964.0) * 400.0 + 964.0 * 964.0 * 6.0;
    assert!((vol(&mut r) - want).abs() < 1.0, "cabinet {} vs {want}", vol(&mut r));
    step(&mut r, "set_appearance", serde_json::json!({ "material": "Oak", "appearance": "oak" }));
    step(&mut r, "save_document", serde_json::json!({ "path": path("Cabinet.mendy"), "overwrite": true }));

    // Drawer: a box with 12 mm walls behind an 18 mm front, a hole for the knob.
    step(&mut r, "new_document", serde_json::json!({ "kind": "part", "discard_changes": true }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-469, 20], "width": 938, "height": 180 }] }));
    step(&mut r, "extrude", serde_json::json!({ "sketch": "Sketch1", "depth": 340, "reverse": true }));
    let top = face(&mut r, DVec3::Y, 200.0);
    step(&mut r, "shell", serde_json::json!({ "thickness": 12, "faces": [top] }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [-480, 0], "width": 960, "height": 238.5 }] }));
    step(&mut r, "extrude", serde_json::json!({ "sketch": "Sketch2", "depth": 18 }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "circle", "center": [0, 119.25], "diameter": 5 }] }));
    step(&mut r, "extrude", serde_json::json!({ "sketch": "Sketch3", "cut": true, "depth": 30, "depth2": 18 }));
    let shell_vol = 938.0 * 180.0 * 340.0 - (938.0 - 24.0) * (180.0 - 12.0) * (340.0 - 24.0);
    let want = shell_vol + 960.0 * 238.5 * 18.0 - std::f64::consts::PI * 6.25 * 30.0;
    assert!((vol(&mut r) - want).abs() < 1.0, "drawer {} vs {want}", vol(&mut r));
    step(&mut r, "set_appearance", serde_json::json!({ "material": "Oak", "appearance": "oak" }));
    step(&mut r, "save_document", serde_json::json!({ "path": path("Drawer.mendy"), "overwrite": true }));

    // Slide: a steel rail.
    step(&mut r, "new_document", serde_json::json!({ "kind": "part", "discard_changes": true }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [0, 0], "width": 12.7, "height": 45 }] }));
    step(&mut r, "extrude", serde_json::json!({ "sketch": "Sketch1", "depth": 340, "reverse": true }));
    step(&mut r, "set_appearance", serde_json::json!({ "material": "AISI 304 Stainless", "appearance": "polished steel" }));
    step(&mut r, "save_document", serde_json::json!({ "path": path("Slide.mendy"), "overwrite": true }));

    // Knob: turned, its profile closed by the centerline.
    step(&mut r, "new_document", serde_json::json!({ "kind": "part", "discard_changes": true }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "polyline", "points": [[0, 0], [6, 0], [6, 12], [14, 18], [16, 24], [14, 30], [0, 30]] }, { "type": "line", "from": [0, -5], "to": [0, 40], "construction": true }] }));
    step(&mut r, "revolve", serde_json::json!({ "sketch": "Sketch1" }));
    assert!(vol(&mut r) > 10000.0, "knob {}", vol(&mut r));
    step(&mut r, "set_appearance", serde_json::json!({ "material": "Brass", "appearance": "polished brass" }));
    step(&mut r, "save_document", serde_json::json!({ "path": path("Knob.mendy"), "overwrite": true }));

    // Assembly.
    step(&mut r, "new_document", serde_json::json!({ "kind": "assembly", "discard_changes": true }));
    step(&mut r, "insert_component", serde_json::json!({ "path": path("Cabinet.mendy"), "position": [0, 0, 0], "fixed": true }));
    for i in 0..4 {
        let y = 18.0 + 2.0 + i as f64 * 240.5;
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Drawer.mendy"), "position": [0, y, 382] }));
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Slide.mendy"), "position": [-482, y + 87.5, 382] }));
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Slide.mendy"), "position": [469.3, y + 87.5, 382] }));
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Knob.mendy"), "position": [0, y + 119.25, 400] }));
        step(&mut r, "move_component", serde_json::json!({ "component": format!("Knob<{}>", i + 1), "rotation_deg": [90, 0, 0], "position": [0, y + 119.25, 400] }));
    }
    let state = step(&mut r, "get_state", serde_json::json!({}));
    println!("{state}");
    let clash = step(&mut r, "check_interference", serde_json::json!({}));
    println!("interference: {clash}");
    step(&mut r, "save_document", serde_json::json!({ "path": path("Drawer Cabinet.mendyasm"), "overwrite": true }));
    step(&mut r, "make_drawing", serde_json::json!({ "dimensions": true }));
    step(&mut r, "save_document", serde_json::json!({ "path": path("Drawer Cabinet.mendydrw"), "overwrite": true }));
    step(&mut r, "export", serde_json::json!({ "path": path("Drawer Cabinet.pdf"), "overwrite": true }));
}

/// The drawer cabinet with mates, so that the drawers slide, and a motion
/// study that opens them one after another and closes them. Files go to
/// DRAWER_OUT, after `design_drawer_cabinet`.
#[test]
#[ignore]
fn design_drawer_motion() {
    design_drawer_cabinet();
    let out = std::env::var("DRAWER_OUT").unwrap_or_else(|_| std::env::temp_dir().join("drawer").to_string_lossy().into_owned());
    let mut r = Rig::new();
    let step = |r: &mut Rig, tool: &str, args: serde_json::Value| -> serde_json::Value {
        let mut k = r.0.remove_non_send::<KernelRes>().unwrap();
        let v = crate::mcp::perform(r.cad(), &mut k.0, tool, &args);
        r.0.insert_non_send(k);
        let text: String = v["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join(" ");
        println!("{tool}: {}", text.chars().take(200).collect::<String>());
        assert!(v["isError"] != true, "{tool} {args}: {text}");
        r.step();
        serde_json::from_str(&text).unwrap_or(serde_json::Value::String(text))
    };
    let path = |n: &str| format!("{out}/{n}");
    // The slide in two: a channel on the cabinet, and a rail on the drawer in it.
    step(&mut r, "new_document", serde_json::json!({ "kind": "part", "discard_changes": true }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "polyline", "closed": true, "points": [[0, 0], [12.7, 0], [12.7, 5], [6.35, 5], [6.35, 40], [12.7, 40], [12.7, 45], [0, 45]] }] }));
    step(&mut r, "extrude", serde_json::json!({ "sketch": "Sketch1", "depth": 340, "reverse": true }));
    step(&mut r, "set_appearance", serde_json::json!({ "material": "AISI 304 Stainless", "appearance": "polished steel" }));
    step(&mut r, "save_document", serde_json::json!({ "path": path("Slide Channel.mendy"), "overwrite": true }));
    step(&mut r, "new_document", serde_json::json!({ "kind": "part", "discard_changes": true }));
    step(&mut r, "create_sketch", serde_json::json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [0, 0], "width": 6, "height": 33 }] }));
    step(&mut r, "extrude", serde_json::json!({ "sketch": "Sketch1", "depth": 330, "reverse": true }));
    step(&mut r, "set_appearance", serde_json::json!({ "material": "AISI 304 Stainless", "appearance": "brushed aluminum" }));
    step(&mut r, "save_document", serde_json::json!({ "path": path("Slide Rail.mendy"), "overwrite": true }));

    // The assembly: placed roughly, then put where they belong by mates.
    step(&mut r, "new_document", serde_json::json!({ "kind": "assembly", "discard_changes": true }));
    step(&mut r, "insert_component", serde_json::json!({ "path": path("Cabinet.mendy"), "position": [0, 0, 0], "fixed": true }));
    let closed = 382.0;
    for i in 0..4 {
        let n = i + 1;
        let y = 20.0 + i as f64 * 240.5;
        let drawer = format!("Drawer<{n}>");
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Drawer.mendy"), "position": [3, y + 5.0, closed - 10.0] }));
        // Centered, at its height, and its front from the cabinet's front plane: the one that moves.
        step(&mut r, "add_mate", serde_json::json!({ "kind": "coincident", "a": { "component": drawer, "plane": "right" }, "b": { "component": "Cabinet<1>", "plane": "right" } }));
        step(&mut r, "add_mate", serde_json::json!({ "kind": "distance", "a": { "component": drawer, "plane": "top" }, "b": { "component": "Cabinet<1>", "plane": "top" }, "value": y }));
        step(&mut r, "add_mate", serde_json::json!({ "kind": "distance", "a": { "component": drawer, "plane": "front" }, "b": { "component": "Cabinet<1>", "plane": "front" }, "value": closed }));
        // Channels fixed to the cabinet (the right one turned round), rails to the drawer.
        let sy = y + 87.5;
        let ch = 2 * i + 1;
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Slide Channel.mendy"), "position": [-482, sy, closed] }));
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Slide Channel.mendy"), "position": [482, sy, closed - 340.0] }));
        step(&mut r, "move_component", serde_json::json!({ "component": format!("Slide Channel<{}>", ch + 1), "rotation_deg": [0, 180, 0], "position": [482, sy, closed - 340.0] }));
        for c in [ch, ch + 1] {
            step(&mut r, "add_mate", serde_json::json!({ "kind": "lock", "a": { "component": format!("Slide Channel<{c}>") }, "b": { "component": "Cabinet<1>" } }));
        }
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Slide Rail.mendy"), "position": [-475.55, sy + 6.0, closed - 5.0] }));
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Slide Rail.mendy"), "position": [469.55, sy + 6.0, closed - 5.0] }));
        for c in [ch, ch + 1] {
            step(&mut r, "add_mate", serde_json::json!({ "kind": "lock", "a": { "component": format!("Slide Rail<{c}>") }, "b": { "component": drawer } }));
        }
        step(&mut r, "insert_component", serde_json::json!({ "path": path("Knob.mendy"), "position": [0, y + 119.25, 400] }));
        step(&mut r, "move_component", serde_json::json!({ "component": format!("Knob<{n}>"), "rotation_deg": [90, 0, 0], "position": [0, y + 119.25, 400] }));
        step(&mut r, "add_mate", serde_json::json!({ "kind": "lock", "a": { "component": format!("Knob<{n}>") }, "b": { "component": drawer } }));
    }
    let state = step(&mut r, "get_state", serde_json::json!({}));
    let comps = state["components"].as_array().unwrap().clone();
    let at = |name: &str| comps.iter().find(|c| c["name"] == name).map(|c| c["position"].clone()).unwrap();
    for i in 0..4 {
        let p = at(&format!("Drawer<{}>", i + 1));
        let y = 20.0 + i as f64 * 240.5;
        assert!((p[0].as_f64().unwrap()).abs() < 1e-6 && (p[1].as_f64().unwrap() - y).abs() < 1e-6 && (p[2].as_f64().unwrap() - closed).abs() < 1e-6, "Drawer<{}> at {p}", i + 1);
    }
    let clash = step(&mut r, "check_interference", serde_json::json!({}));
    assert!(clash["overlaps"].as_array().is_some_and(|l| l.is_empty()), "{clash}");
    let mates: Vec<String> = state["mates"].as_array().unwrap().iter().filter_map(|m| m["name"].as_str().map(String::from)).collect();
    println!("mates: {mates:?}");
    // The motion: the drawers open one after another, a second each, stay
    // open, then close together.
    let fronts: Vec<String> = state["mates"].as_array().unwrap().iter().filter(|m| m["kind"].as_str().is_some_and(|k| k.eq_ignore_ascii_case("distance")) && m["value"].as_f64().is_some_and(|v| (v - closed).abs() < 1e-6)).filter_map(|m| m["name"].as_str().map(String::from)).collect();
    assert_eq!(fronts.len(), 4, "{:?}", state["mates"]);
    for (i, m) in fronts.iter().enumerate() {
        let t0 = 0.5 + i as f64 * 1.0;
        for (t, v) in [(0.0, closed), (t0, closed), (t0 + 1.0, closed + 300.0), (5.5, closed + 300.0), (7.0, closed)] {
            step(&mut r, "add_motion_key", serde_json::json!({ "time": t, "mate": m, "value": v }));
        }
    }
    let run = step(&mut r, "run_motion", serde_json::json!({ "duration": 7.5, "fps": 30, "times": [0.0, 2.5, 6.0], "show_at": 0.0 }));
    // At 2.5 s the first two are out by 300, the others in; rails and knobs go along.
    let pos = |k: usize, name: &str| run["at"][k]["components"].as_array().unwrap().iter().find(|c| c["name"] == name).map(|c| c["position"][2].as_f64().unwrap()).unwrap();
    for (name, z) in [("Drawer<1>", closed + 300.0), ("Drawer<2>", closed + 300.0), ("Drawer<3>", closed), ("Drawer<4>", closed), ("Slide Rail<1>", closed - 5.0 + 300.0), ("Knob<1>", 700.0), ("Slide Channel<1>", closed), ("Knob<4>", 400.0)] {
        assert!((pos(1, name) - z).abs() < 1e-3, "{name} at 2.5 s: {} not {z}", pos(1, name));
    }
    // At 6 s they are all on their way back in.
    assert!(pos(2, "Drawer<1>") < closed + 300.0 - 1.0 && pos(2, "Drawer<1>") > closed, "{}", pos(2, "Drawer<1>"));
    // Between two frames (30 a second): between where they are at those frames.
    let run = step(&mut r, "run_motion", serde_json::json!({ "times": [1.0, 1.0 + 1.0 / 60.0, 1.0 + 1.0 / 30.0], "show_at": 0.0 }));
    let pos = |k: usize| run["at"][k]["components"].as_array().unwrap().iter().find(|c| c["name"] == "Drawer<1>").map(|c| c["position"][2].as_f64().unwrap()).unwrap();
    let (a, m, b) = (pos(0), pos(1), pos(2));
    assert!(a < m && m < b && (m - (a + b) / 2.0).abs() < 0.2 * (b - a), "{a} {m} {b}");
    step(&mut r, "save_document", serde_json::json!({ "path": path("Drawer Cabinet Motion.mendyasm"), "overwrite": true }));
}

/// A 400 × 200 × 10 plate with `n` square holes, one feature each: long
/// enough to build that it does not fit in a frame.
fn holed_plate(name: &str, n: usize) -> Document {
    let mut d = Document::new(name);
    let rect = |d: &mut Document, x: f64, y: f64, w: f64, h: f64| {
        let mut s = Sketch::new();
        let p: Vec<_> = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
        d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s })
    };
    let id = rect(&mut d, 0.0, 0.0, 400.0, 200.0);
    d.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 10.0, ..Default::default() } });
    for i in 0..n {
        let (x, y) = (10.0 + (i % 19) as f64 * 20.0, 10.0 + (i / 19) as f64 * 20.0);
        let s = rect(&mut d, x, y, 6.0, 6.0);
        d.add_feature(FeatureKind::Extrude { sketch: s, cut: true, params: ExtrudeParams { depth: 10.0, reverse: true, ..Default::default() } });
    }
    d
}

impl Rig {
    /// Frames until what the build thread is doing is done.
    fn settle(&mut self) {
        for _ in 0..20_000 {
            self.step_once();
            if !self.cad().lent {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the thread did not end");
    }

    /// Frames until the build is done; whether the kernel was lent to the
    /// build thread on the way, and the longest frame (ms).
    fn build_frames(&mut self) -> (bool, u128) {
        let (mut lent, mut longest) = (false, 0);
        for _ in 0..200_000 {
            let t = std::time::Instant::now();
            self.step_once();
            longest = longest.max(t.elapsed().as_millis());
            lent |= self.cad().lent;
            if !self.cad().needs_rebuild {
                return (lent, longest);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("the build did not end");
    }
}

/// A document kept as a tab keeps its kernel: coming back to it builds
/// nothing again.
#[test]
fn tabs_keep_their_kernels() {
    let mut r = Rig::new();
    let doc = holed_plate("Plate", 24);
    r.cad().doc = doc.clone();
    r.cad().home = false;
    r.cad().needs_rebuild = true;
    r.build_frames();
    let want = r.cad().out.volume;
    let warmed = |r: &mut Rig| r.0.get_non_send::<KernelRes>().unwrap().0.warmed(&doc);
    assert_eq!(warmed(&mut r), doc.active_len());
    // New Part: its own kernel; the plate's is kept with its tab.
    commands::fresh_doc(r.cad());
    r.cad().needs_rebuild = true;
    r.build_frames();
    assert_eq!(warmed(&mut r), 0);
    assert_eq!(r.0.get_non_send::<KernelRes>().unwrap().1.len(), 1);
    // Back to the plate: all of it is built already.
    r.cad().tab_req = Some(0);
    r.step_once();
    assert_eq!(r.cad().doc.name, "Plate");
    assert_eq!(warmed(&mut r), doc.active_len());
    let t = std::time::Instant::now();
    r.build_frames();
    println!("back to the plate in {} ms", t.elapsed().as_millis());
    assert!((r.cad().out.volume - want).abs() < 1e-6);
    // And to the new part again, and back: the kernels change places.
    r.cad().tab_req = Some(1);
    r.step_once();
    r.build_frames();
    assert_eq!(warmed(&mut r), 0);
    r.cad().tab_req = Some(0);
    r.step_once();
    assert_eq!(warmed(&mut r), doc.active_len());
    // The plate closed: its kernel goes, the new part's comes back.
    commands::close_doc(r.cad());
    r.step_once();
    assert_eq!(r.0.get_non_send::<KernelRes>().unwrap().1.len(), 0);
}

/// An assembly opened by a tool is there for the next tool, also after a frame
/// has passed, and the document it took the place of keeps its own kernel.
#[test]
fn a_document_opened_by_a_tool_stays_built() {
    use serde_json::json;
    let mut r = Rig::new();
    let dir = std::env::temp_dir().join(format!("mendy-opened-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let call = |r: &mut Rig, tool: &str, args: serde_json::Value| -> serde_json::Value {
        let mut k = r.0.remove_non_send::<KernelRes>().unwrap();
        let v = crate::mcp::perform(r.cad(), &mut k.0, tool, &args);
        r.0.insert_non_send(k);
        let text: String = v["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join(" ");
        assert!(v["isError"] != true, "{tool}: {text}");
        r.step();
        serde_json::from_str(&text).unwrap_or(v)
    };
    r.cad().home = false;
    call(&mut r, "box", json!({ "corner": [0, 0, 0], "size": [20, 20, 20] }));
    call(&mut r, "save_document", json!({ "path": dir.join("Cube.mcpart") }));
    call(&mut r, "new_document", json!({ "kind": "assembly" }));
    call(&mut r, "insert_component", json!({ "path": dir.join("Cube.mcpart"), "positions": [[0, 0, 0], [10, 0, 0]] }));
    call(&mut r, "save_document", json!({ "path": dir.join("Two.mcasm") }));
    let clash = call(&mut r, "check_interference", json!({}));
    let mass = call(&mut r, "mass_properties", json!({}));
    call(&mut r, "new_document", json!({ "kind": "part" }));
    call(&mut r, "box", json!({ "corner": [0, 0, 0], "size": [5, 5, 5] }));
    call(&mut r, "open_document", json!({ "path": dir.join("Two.mcasm"), "discard_changes": true }));
    r.step();
    assert!(clash.to_string().contains("4000"), "{clash}");
    assert_eq!(call(&mut r, "check_interference", json!({})), clash);
    assert_eq!(call(&mut r, "mass_properties", json!({})), mass);
    assert_eq!(r.0.get_non_send::<KernelRes>().unwrap().0.bodies().len(), 2);
    // And the other documents' kernels hold their own models.
    let tabs = r.cad().tabs.len();
    for i in 0..tabs {
        r.cad().tab_req = Some(i);
        r.step();
        r.build_frames();
        let want = if r.cad().in_assembly() { 2 } else { r.cad().out.bodies.len() };
        let (name, got) = (r.cad().doc.name.clone(), r.0.get_non_send::<KernelRes>().unwrap().0.bodies().len());
        assert_eq!(got, want, "tab {i} {name}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn long_build_on_another_thread() {
    let mut r = Rig::new();
    let doc = holed_plate("Plate", 24);
    // What it should come to, built here at once.
    let t = std::time::Instant::now();
    let want = mendy_kernel::Kernel::new().rebuild(&doc, None);
    println!("built at once in {} ms", t.elapsed().as_millis());
    assert!(want.errors.is_empty(), "{:?}", want.errors);
    assert!((want.volume - (400.0 * 200.0 - 24.0 * 36.0) * 10.0).abs() < 1e-3, "{}", want.volume);

    r.cad().doc = doc.clone();
    r.cad().home = false;
    r.cad().opening = true;
    r.cad().needs_rebuild = true;
    let (lent, longest) = r.build_frames();
    assert!(lent, "the build should have gone to the thread");
    // No frame waits for a feature: only the first (a frame's worth) and the
    // last (putting the model on the screen) do any work.
    println!("longest frame {longest} ms");
    let cad = r.cad();
    assert!(!cad.lent && cad.loading.is_none());
    assert!((cad.out.volume - want.volume).abs() < 1e-6);
    assert_eq!((cad.out.faces.len(), cad.out.edges.len()), (want.faces.len(), want.edges.len()));
    // The kernel came back, with what it built.
    let k = &r.0.get_non_send::<KernelRes>().unwrap().0;
    assert_eq!(k.warmed(&doc), doc.active_len());

    // Cancel while the thread builds: home at once, and the next file builds.
    // Not in the kernel's cache: the plate is a little longer.
    let mut other = holed_plate("Plate 2", 26);
    if let Some(FeatureKind::Extrude { params, .. }) = other.features.get_mut(1).map(|f| &mut f.kind) {
        params.depth = 11.0;
    }
    r.cad().doc = other;
    r.cad().opening = true;
    r.cad().needs_rebuild = true;
    for _ in 0..1000 {
        r.step_once();
        if r.cad().lent {
            break;
        }
    }
    assert!(r.cad().lent);
    let l = r.cad().loading.clone().unwrap();
    assert!(l.step.starts_with("Feature ") && l.opening, "{l:?}");
    commands::reset_doc(r.cad());
    r.cad().home = true;
    r.step_once();
    assert!(!r.cad().lent && r.cad().loading.is_none());
    r.cad().home = false;
    r.cad().doc = doc.clone();
    r.cad().needs_rebuild = true;
    r.build_frames();
    assert!((r.cad().out.volume - want.volume).abs() < 1e-6);
}

#[test]
fn long_assembly_build_on_another_thread() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    for (i, n) in ["Plate A", "Plate B", "Plate C"].iter().enumerate() {
        let text = Ok(holed_plate(n, 8 + i * 2).to_json());
        crate::assembly::inserted(r.cad(), crate::platform::Opened { pick: crate::platform::Pick::Component, name: format!("{n}.mendy"), path: Some(format!("/nowhere/{n}.mendy").into()), text, bytes: None });
        r.frame();
        r.build_frames();
    }
    let want: Vec<f64> = r.cad().out.bodies.iter().map(|b| b.volume).collect();
    assert_eq!(want.len(), 3);
    // As if just opened, with an empty kernel.
    crate::assembly::forget_built(r.cad());
    r.0.insert_non_send(KernelRes::new());
    r.cad().opening = true;
    r.cad().needs_rebuild = true;
    let (lent, longest) = r.build_frames();
    println!("longest frame {longest} ms");
    assert!(lent, "the parts should have been built on the thread");
    let got: Vec<f64> = r.cad().out.bodies.iter().map(|b| b.volume).collect();
    assert_eq!(got.len(), 3);
    assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-6), "{got:?} vs {want:?}");
    assert!(!r.cad().lent && r.cad().loading.is_none());
}

#[test]
fn slow_feature_skipped_or_rolled_back_while_opening() {
    for skip in [true, false] {
        let mut r = Rig::new();
        let doc = holed_plate(if skip { "Skip" } else { "Stop" }, 26);
        r.cad().doc = doc.clone();
        r.cad().home = false;
        r.cad().opening = true;
        r.cad().needs_rebuild = true;
        // On the thread, at some feature: that one is given up.
        let mut at = None;
        for _ in 0..1000 {
            r.step_once();
            // Not the plate itself: a hole, which is left out or rolled back before.
            at = r.cad().loading.as_ref().and_then(|l| l.feature).filter(|id| r.cad().lent && doc.index_of(*id).is_some_and(|i| i >= 2));
            if at.is_some() {
                break;
            }
        }
        let id = at.expect("a feature being built on the thread");
        let i = doc.index_of(id).unwrap();
        commands::interrupt_build(r.cad(), id, skip);
        assert!(!r.cad().lent && r.cad().needs_rebuild);
        r.build_frames();
        let cad = r.cad();
        // What is left: the plate and the holes before (and, skipping, after).
        let cuts_before = doc.features[..i].iter().filter(|f| matches!(f.kind, FeatureKind::Extrude { cut: true, .. })).count();
        // Skipping a hole's sketch or its cut takes that hole away (a cut
        // without its sketch fails).
        let holes = if skip { 26 - usize::from(i >= 2) } else { cuts_before };
        let want = (400.0 * 200.0 - holes as f64 * 36.0) * 10.0;
        assert!((cad.out.volume - want).abs() < 1e-3, "skip {skip} at {i}: {} vs {want}", cad.out.volume);
        if skip {
            assert!(cad.doc.get(id).unwrap().suppressed && cad.doc.rollback.is_none());
        } else {
            assert_eq!(cad.doc.rollback, Some(i));
        }
        // Undo brings it back as it was.
        assert_eq!(cad.undo.back().map(|d| d.features[i].suppressed), Some(false));
        assert!(cad.dirty_file);
    }
}

/// The flat pattern DXF names its bends and lists them in a bend table.
#[test]
fn flat_dxf_has_a_bend_table() {
    use mendy_kernel::sheet::{BendNote, Flat};
    let v = |x: f64, y: f64| mendy_document::DVec2::new(x, y);
    let flat = Flat {
        outlines: vec![vec![v(0.0, 0.0), v(100.0, 0.0), v(100.0, 60.0), v(0.0, 60.0), v(0.0, 0.0)]],
        bends: vec![(v(0.0, 20.0), v(100.0, 20.0)), (v(0.0, 40.0), v(100.0, 40.0))],
        table: vec![
            BendNote { line: (v(0.0, 20.0), v(100.0, 20.0)), up: true, angle_deg: 90.0, radius: 2.0 },
            BendNote { line: (v(0.0, 40.0), v(100.0, 40.0)), up: false, angle_deg: 45.0, radius: 1.5 },
        ],
    };
    let dxf = commands::flat_dxf(&flat);
    for want in ["BEND TABLE", "B1", "B2", "UP", "DOWN", "90.0%%d", "45.0%%d", "1.50"] {
        assert!(dxf.contains(want), "{want} is missing");
    }
}

/// Sketch Picture takes JPEG (gray ones too) and BMP, and says plainly what
/// it cannot take.
#[test]
fn pictures_of_other_kinds() {
    let hex = "ffd8ffe000104a46494600010100000100010000ffdb004300100b0c0e0c0a100e0d0e1211101318281a181616183123251d283a333d3c3933383740485c4e404457453738506d51575f626768673e4d71797064785c656763ffc0000b080002000401011100ffc4001f0000010501010101010100000000000000000102030405060708090a0bffc400b5100002010303020403050504040000017d01020300041105122131410613516107227114328191a1082342b1c11552d1f02433627282090a161718191a25262728292a3435363738393a434445464748494a535455565758595a636465666768696a737475767778797a838485868788898a92939495969798999aa2a3a4a5a6a7a8a9aab2b3b4b5b6b7b8b9bac2c3c4c5c6c7c8c9cad2d3d4d5d6d7d8d9dae1e2e3e4e5e6e7e8e9eaf1f2f3f4f5f6f7f8f9faffda0008010100003f002bffd9";
    let jpeg: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
    let (blob, ratio) = crate::looks_ui::picture(&jpeg).unwrap();
    assert!((ratio - 2.0).abs() < 1e-9);
    let (px, size) = crate::home::decode(&blob.unpack().unwrap()).unwrap();
    assert_eq!(size, [4, 2]);
    assert!((px[0] as i32 - 128).abs() < 8 && px[3] == 255, "{:?}", &px[..4]);
    // A BMP, 2 × 1, 24 bits: a blue and a red pixel, rows padded to 4 bytes.
    let mut bmp = b"BM".to_vec();
    bmp.extend(62u32.to_le_bytes());
    bmp.extend([0; 4]);
    bmp.extend(54u32.to_le_bytes());
    bmp.extend(40u32.to_le_bytes());
    bmp.extend(2i32.to_le_bytes());
    bmp.extend(1i32.to_le_bytes());
    bmp.extend(1u16.to_le_bytes());
    bmp.extend(24u16.to_le_bytes());
    bmp.extend([0; 24]);
    bmp.extend([255, 0, 0, 0, 0, 255, 0, 0]);
    let (blob, ratio) = crate::looks_ui::picture(&bmp).unwrap();
    assert!((ratio - 2.0).abs() < 1e-9);
    let (px, _) = crate::home::decode(&blob.unpack().unwrap()).unwrap();
    assert_eq!(&px[..8], &[0, 0, 255, 255, 255, 0, 0, 255]);
    // What cannot be used says what to do.
    let webp = b"RIFF\x10\0\0\0WEBPVP8 ";
    assert!(crate::looks_ui::picture(webp).unwrap_err().contains("WebP"));
    assert!(crate::looks_ui::picture(b"GIF89a").unwrap_err().contains("PNG or JPEG"));
    assert!(crate::looks_ui::picture(b"hello").is_err());
}

/// Undo after Save leaves something to save; back at the saved state
/// (Undo or Redo) there is nothing.
#[test]
fn undo_and_redo_know_what_was_saved() {
    let dir = std::env::temp_dir().join(format!("mendy-undo-saved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = Rig::new();
    r.cad().home = false;
    r.cad().checkpoint();
    r.cad().doc.color = [0.1, 0.2, 0.3];
    r.cad().path = Some(dir.join("u.mendy"));
    commands::save_doc(r.cad(), false);
    assert!(!r.cad().dirty_file);
    r.cad().undo();
    assert!(r.cad().dirty_file, "before the save: there is something to save");
    r.cad().redo();
    assert!(!r.cad().dirty_file, "the saved state again");
    r.cad().checkpoint();
    r.cad().doc.color = [0.4, 0.5, 0.6];
    assert!(r.cad().dirty_file);
    r.cad().undo();
    assert!(!r.cad().dirty_file, "the change undone: as saved");
    // Never saved: every state may need saving.
    let mut r = Rig::new();
    r.cad().home = false;
    r.cad().dirty_file = true;
    r.cad().checkpoint();
    r.cad().doc.color = [0.1, 0.2, 0.3];
    r.cad().undo();
    assert!(r.cad().dirty_file);
    let _ = std::fs::remove_dir_all(dir);
}

/// Two open documents with one name are asked about one by one.
#[test]
fn same_names_are_asked_apart() {
    use crate::platform::Answer;
    use crate::prompt::{Next, answer};
    let mut r = Rig::new();
    r.cad().home = false;
    r.cad().doc.name = "Part1".into();
    r.cad().dirty_file = true;
    commands::fresh_doc(r.cad());
    r.cad().doc.name = "Part1".into();
    r.cad().dirty_file = true;
    assert_eq!(r.cad().tabs.len(), 1);
    assert!(!commands::confirm_discard(r.cad(), Next::Quit));
    answer(r.cad(), Answer::Discard);
    assert!(!r.cad().quit && r.cad().prompt.as_ref().is_some_and(|p| p.name == "Part1"), "the other Part1 is asked too");
    answer(r.cad(), Answer::Cancel);
    assert!(!r.cad().quit);
}

/// A save that cannot be written leaves the file there was.
#[test]
fn saving_is_all_or_nothing() {
    let dir = std::env::temp_dir().join(format!("mendy-atomic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.mendy");
    std::fs::write(&f, "old").unwrap();
    crate::platform::write_atomic(&f, "new").unwrap();
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "new");
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 1, "nothing left beside it: {left:?}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let failed = crate::platform::write_atomic(&f, "newer");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(failed.is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "new", "the old file is whole");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// An appearance on a feature goes on the faces it made, not on the plate
/// it stands on, and follows them when the plate is made thicker.
#[test] fn appearance_on_a_feature() {
    use mendy_document::looks::Target;
    let mut r = Rig::new();
    r.block();
    r.sketch_on_top_face();
    r.tool(SketchTool::Circle);
    r.click(0., 0., 10.);
    r.click(4., 0.3, 10.);
    r.extrude();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    let boss = r.cad().doc.features.last().unwrap().id;
    let red = mendy_document::looks::find("red high gloss plastic").unwrap();
    crate::looks_ui::paint(r.cad(), Target::Feature(boss), red.clone());
    crate::looks::resolve(r.cad());
    assert!(r.cad().needs_rebuild, "the faces of the feature are found by a rebuild");
    r.step();
    let check = |r: &mut Rig, top: f64| {
        crate::looks::resolve(r.cad());
        let cad = r.cad();
        let red_faces: Vec<usize> = (0..cad.out.faces.len()).filter(|f| cad.looks.of(*f).is_some_and(|a| a.name == red.name)).collect();
        let above: Vec<usize> = (0..cad.out.faces.len()).filter(|f| cad.out.faces[*f].center.z > top + 0.01).collect();
        assert!(red_faces.len() >= 2, "boss side and top: {red_faces:?}");
        assert_eq!(red_faces, above, "only the boss is red");
    };
    check(&mut r, 10.);
    // The plate thicker: the boss moves up, and stays red alone.
    let FeatureKind::Extrude { params, .. } = &mut r.cad().doc.features[1].kind else { panic!("the plate") };
    params.depth = 14.;
    r.cad().needs_rebuild = true;
    r.step();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    check(&mut r, 14.);
}

/// Issue 9: a circle on a corner of a rectangle. Its contours cross, so
/// Extrude asks for areas; the areas picked are extruded; deleting the
/// extrude keeps its sketch unless asked.
#[test] fn crossing_contours_are_picked_and_the_sketch_stays_when_deleted() {
    let mut r = Rig::new();
    let mut d = Document::new("Corner");
    let mut s = Sketch::new();
    let p: Vec<_> = [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let c = s.add_point(DVec2::ZERO);
    s.add_entity(mendy_document::sketch::EntityKind::Circle { center: c, radius: 10.0 }, false);
    let sk = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    let ex = d.add_feature(FeatureKind::Extrude { sketch: sk, cut: false, params: ExtrudeParams { depth: 10.0, ..Default::default() } });
    // A copy to try by hand.
    if let Ok(p) = std::env::var("MENDY_KEEP_CORNER") {
        let mut only = d.clone();
        only.features.retain(|f| f.id == sk);
        std::fs::write(p, only.to_json()).unwrap();
    }
    r.cad().doc = d;
    r.cad().needs_rebuild = true;
    r.step();
    let err = r.cad().out.errors.get(&ex).cloned().unwrap_or_default();
    assert!(err.contains("Selected Contours"), "{err}");
    let volume = |r: &mut Rig| r.cad().out.bodies.iter().map(|b| b.volume).sum::<f64>();
    let pick = |r: &mut Rig, picks: Vec<[f64; 2]>| {
        if let Some(FeatureKind::Extrude { params, .. }) = r.cad().doc.get_mut(ex).map(|f| &mut f.kind) {
            params.contours = picks;
        }
        r.cad().needs_rebuild = true;
        r.step();
        assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    };
    // The rectangle and the quarter of the circle in it: the rectangle.
    pick(&mut r, vec![[30.0, 10.0], [3.0, 3.0]]);
    assert!((volume(&mut r) - 8000.0).abs() < 1.0, "{}", volume(&mut r));
    // With the rest of the circle.
    pick(&mut r, vec![[30.0, 10.0], [3.0, 3.0], [-3.0, -3.0]]);
    let want = (800.0 + 0.75 * std::f64::consts::PI * 100.0) * 10.0;
    assert!((volume(&mut r) - want).abs() < 2.0, "{} {want}", volume(&mut r));
    // Only the quarter.
    pick(&mut r, vec![[3.0, 3.0]]);
    assert!((volume(&mut r) - 0.25 * std::f64::consts::PI * 1000.0).abs() < 1.0, "{}", volume(&mut r));
    // A new extrude of the sketch asks for its areas first.
    r.cad().selection = vec![Sel::Feature(sk)];
    crate::commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    assert_eq!(r.cad().pm.as_ref().map(|p| p.focus), Some(PmFocus::Contours));
    crate::commands::cancel_pm(r.cad());
    // Delete asks first; the sketch stays unless absorbed features go too.
    r.cad().selection = vec![Sel::Feature(ex)];
    r.cad().home = false;
    r.0.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Delete);
    r.0.run_system_once(crate::part_mode::shortcuts).unwrap();
    r.0.resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::Delete);
    r.0.resource_mut::<ButtonInput<KeyCode>>().clear();
    let c = r.cad().confirm_delete.clone().expect("Confirm Delete");
    assert!(!c.absorbed && c.children);
    assert_eq!(r.cad().doc.going_with(&[ex], true, true).0, vec![sk]);
    r.cad().confirm_delete = None;
    crate::commands::delete_features_with(r.cad(), &[ex], false, true);
    assert!(r.cad().doc.get(sk).is_some() && r.cad().doc.get(ex).is_none());
    r.cad().undo();
    crate::commands::delete_features_with(r.cad(), &[ex], true, true);
    assert!(r.cad().doc.get(sk).is_none());
    // A sketch deleted takes its extrude along only as a child feature.
    r.cad().undo();
    assert_eq!(r.cad().doc.going_with(&[sk], false, true).1, vec![ex]);
    crate::commands::delete_features_with(r.cad(), &[sk], false, false);
    assert!(r.cad().doc.get(ex).is_some());
}

// ---------------------------------------------------------------------
// Picking with boxes
// ---------------------------------------------------------------------

/// A ball of `n` × `n/2` quads, a box, two triangles on top of each other
/// (two faces as near), and one of no face in front of the box; edges along
/// the ball's parallels and the box's corners.
fn pick_model(n: usize) -> mendy_kernel::BuildOutput {
    let mut m = mendy_kernel::RenderMesh::default();
    let tri = |m: &mut mendy_kernel::RenderMesh, p: [Vec3; 3], face: usize| {
        let at = m.positions.len() as u32;
        let nrm = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        for q in p {
            m.positions.push(q.into());
            m.normals.push(nrm.into());
        }
        m.indices.extend([at, at + 1, at + 2]);
        m.tri_face.push(face);
    };
    let ball = |i: usize, j: usize| {
        let (a, b) = (i as f32 / n as f32 * std::f32::consts::TAU, j as f32 / (n / 2) as f32 * std::f32::consts::PI);
        Vec3::new(a.cos() * b.sin(), a.sin() * b.sin(), b.cos()) * 20.0
    };
    for i in 0..n {
        for j in 0..n / 2 {
            let face = j * 4 / (n / 2);
            tri(&mut m, [ball(i, j), ball(i + 1, j), ball(i + 1, j + 1)], face);
            tri(&mut m, [ball(i, j), ball(i + 1, j + 1), ball(i, j + 1)], face);
        }
    }
    let c = Vec3::new(40., 0., 0.);
    for (k, ax) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate() {
        let (u, v) = (ax.any_orthonormal_pair().0 * 5., ax.any_orthonormal_pair().1 * 5.);
        for side in [-1., 1.] {
            let o = c + ax * 5. * side;
            tri(&mut m, [o - u - v, o + u - v, o + u + v], 10 + k);
            tri(&mut m, [o - u - v, o + u + v, o - u + v], 10 + k);
        }
    }
    let q = [Vec3::new(-10., -10., 30.), Vec3::new(10., -10., 30.), Vec3::new(0., 10., 30.)];
    tri(&mut m, q, 20);
    tri(&mut m, q, 21);
    tri(&mut m, [Vec3::new(30., -8., 12.), Vec3::new(50., -8., 12.), Vec3::new(40., 8., 12.)], usize::MAX);
    let mut edges = vec![];
    for j in 1..n / 2 {
        edges.push(mendy_kernel::EdgeInfo { points: (0..=n).map(|i| ball(i, j).as_dvec3()).collect(), fine: vec![], long: 0.0, solid: 0, index: edges.len() });
    }
    for k in 0..8 {
        let s = |b: usize| if k & b == 0 { -5. } else { 5. };
        let p = c.as_dvec3() + DVec3::new(s(1), s(2), s(4));
        edges.push(mendy_kernel::EdgeInfo { points: vec![p, p + DVec3::new(0., 0., -2. * s(4))], fine: vec![], long: 0.0, solid: 0, index: edges.len() });
    }
    mendy_kernel::BuildOutput { mesh: m, edges, bbox: Some((DVec3::splat(-25.), DVec3::new(50., 25., 35.))), ..Default::default() }
}

#[test]
fn picks_with_boxes_match_picks_of_every_triangle() {
    let mut cad = Cad::default();
    cad.out = pick_model(48);
    cad.out_changed();
    let mut seed = 7u64;
    let mut rnd = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f32 / (1u64 << 31) as f32
    };
    let (mut faces, mut edges) = (0, 0);
    for k in 0..400 {
        let rot = Quat::from_euler(EulerRot::YXZ, rnd() * 6.3, rnd() * 6.3, rnd() * 6.3);
        let eye = (k % 2 == 1).then(|| 60. + rnd() * 300.);
        let vi = ViewInfo { target: Vec3::new(rnd() * 40. - 10., rnd() * 20. - 10., rnd() * 20. - 10.), rot, scale: 0.05 + rnd() * 0.1, eye, viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true, reach: 1.0 };
        for _ in 0..5 {
            let s = Vec2::new(rnd() * 1000., rnd() * 800.);
            let (fast, slow) = (crate::view::pick_face(&cad, &vi, s), crate::view::pick_face_slowly(&cad, &vi, s));
            assert_eq!(fast, slow, "view {k}, cursor {s}");
            faces += fast.is_some() as usize;
            for depth in [None, fast.map(|f| f.1)] {
                let tol = 2. + rnd() * 30.;
                let (fast, slow) = (crate::view::pick_edge(&cad, &vi, s, tol, depth), crate::view::pick_edge_slowly(&cad, &vi, s, tol, depth));
                assert_eq!(fast, slow, "view {k}, cursor {s}, tolerance {tol}");
                edges += fast.is_some() as usize;
            }
        }
    }
    // Most rays met something, so that the test means something.
    assert!(faces > 300 && edges > 300, "{faces} faces, {edges} edges hit");
    // Two faces as near: the first, as before.
    let top = ViewInfo { target: Vec3::new(0., -2., 0.), rot: Quat::IDENTITY, scale: 0.1, eye: None, viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true, reach: 1.0 };
    let s = top.to_screen(Vec3::new(0., -2., 30.));
    assert_eq!(crate::view::pick_face(&cad, &top, s).map(|f| f.0), Some(20));
    // A triangle of no face in front hides what is behind it.
    let s = top.to_screen(Vec3::new(40., -2., 12.));
    assert_eq!(crate::view::pick_face(&cad, &top, s), None);
    assert_eq!(crate::view::pick_face_slowly(&cad, &top, s), None);
}

/// How much quicker the boxes are on a ball of 160 000 triangles; the
/// numbers are printed (`--nocapture`).
#[test]
fn picks_with_boxes_are_quicker() {
    let mut cad = Cad::default();
    cad.out = pick_model(400);
    cad.out_changed();
    let vi = ViewInfo { target: Vec3::ZERO, rot: Quat::from_rotation_x(0.6), scale: 0.06, eye: Some(200.), viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true, reach: 1.0 };
    let spots: Vec<Vec2> = (0..20).map(|i| Vec2::new(300. + i as f32 * 20., 250. + i as f32 * 15.)).collect();
    let t = std::time::Instant::now();
    let _ = crate::view::pick_face(&cad, &vi, spots[0]);
    let build = t.elapsed();
    let t = std::time::Instant::now();
    let fast: Vec<_> = spots.iter().map(|s| (crate::view::pick_face(&cad, &vi, *s), crate::view::pick_edge(&cad, &vi, *s, 5., None))).collect();
    let quick = t.elapsed() / spots.len() as u32;
    let t = std::time::Instant::now();
    let slow: Vec<_> = spots.iter().map(|s| (crate::view::pick_face_slowly(&cad, &vi, *s), crate::view::pick_edge_slowly(&cad, &vi, *s, 5., None))).collect();
    let before = t.elapsed() / spots.len() as u32;
    assert_eq!(fast, slow);
    println!("{} triangles: boxes made in {build:?}; a pick (face and edge) {before:?} before, {quick:?} with the boxes", cad.out.mesh.tri_face.len());
    assert!(quick < before, "{quick:?} against {before:?}");
}

#[test]
fn colored_model_keeps_its_vertices_shared() {
    let out = pick_model(8);
    let m = &out.mesh;
    // A color for each face: every vertex keeps one color.
    let colors: Vec<[f32; 4]> = m.tri_face.iter().map(|f| [(*f % 7) as f32 / 7., 0.5, 0.5, 1.]).collect();
    let mesh = crate::scene::indexed_colored(m, None, &colors).expect("shared");
    assert_eq!(mesh.count_vertices(), m.positions.len());
    assert_eq!(mesh.indices().unwrap().len(), m.indices.len());
    // Some triangles left out: only theirs are drawn.
    let some: Vec<usize> = (0..m.tri_face.len()).step_by(3).collect();
    let mesh = crate::scene::indexed_colored(m, Some(&some), &colors).expect("shared");
    assert_eq!(mesh.indices().unwrap().len(), some.len() * 3);
    // Two triangles sharing a vertex in two colors: each needs its own.
    let mut m2 = m.clone();
    m2.indices[3] = m2.indices[0];
    let mut two = colors.clone();
    two[1] = [1., 0., 0., 1.];
    two[0] = [0., 1., 0., 1.];
    assert!(crate::scene::indexed_colored(&m2, None, &two).is_none());
}

/// A middle click picks what the view turns about: a vertex, a straight
/// edge as an axis, or the point of a face; nothing, the middle again.
#[test]
fn middle_click_pivots() {
    use crate::view::Pivot;
    let mut r = Rig::new();
    r.block();
    let vi = r.0.resource::<ViewInfo>().clone();
    let cad = r.0.resource::<Cad>();
    let at = |p: DVec3| vi.to_screen_d(p);
    match crate::view::pick_pivot(cad, &vi, at(DVec3::new(5., 3., 10.))) {
        Some(Pivot::Point(p)) => assert!(p.distance(Vec3::new(5., 3., 10.)) < 0.05, "{p}"),
        other => panic!("{other:?}"),
    }
    match crate::view::pick_pivot(cad, &vi, at(DVec3::new(5., -10., 10.))) {
        Some(Pivot::Axis(p, d)) => assert!((p.y + 10.).abs() < 1e-3 && d.abs().distance(Vec3::X) < 1e-4, "{p} {d}"),
        other => panic!("{other:?}"),
    }
    match crate::view::pick_pivot(cad, &vi, at(DVec3::new(20., 10., 10.))) {
        Some(Pivot::Point(p)) => assert!(p.distance(Vec3::new(20., 10., 10.)) < 1e-3, "{p}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(crate::view::pick_pivot(cad, &vi, at(DVec3::new(60., 60., 10.))), None);
}

/// A component dragged is drawn moved as a piece: the whole assembly is not
/// put together again for each move, only when the drag ends.
#[test]
fn dragged_component_moves_as_a_piece() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    r.insert_block();
    r.insert_block();
    let before = r.cad().out_version;
    let top = |r: &mut Rig| r.cad().out.bbox.unwrap().1.y;
    assert!((top(&mut r) - 10.0).abs() < 1e-3);
    let (from, to) = (DVec3::new(40.0, 5.0, 5.0), DVec3::new(40.0, 25.0, 5.0));
    r.at(from);
    r.frame();
    r.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    r.frame();
    for k in 1..=4 {
        r.at(from.lerp(to, k as f64 / 4.0));
        r.frame();
    }
    // Moved as a piece; the picture itself is where it was.
    let m = r.cad().moving.as_ref().expect("drawn as pieces");
    assert_eq!(m.comps.len(), 2);
    assert!(m.comps[0].delta.1.length() < 1e-9, "the fixed one stays");
    assert!(m.comps[1].delta.1.distance(DVec3::new(0.0, 20.0, 0.0)) < 0.05, "{}", m.comps[1].delta.1);
    assert!((top(&mut r) - 10.0).abs() < 1e-3);
    assert_eq!(r.cad().out_version, before);
    r.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    r.frame();
    // Put together again where it is now.
    assert!(r.cad().moving.is_none());
    assert!((top(&mut r) - 30.0).abs() < 0.05, "{}", top(&mut r));
    assert!(r.pose(1).distance(DVec3::new(30.0, 20.0, 0.0)) < 0.05, "{}", r.pose(1));
}

/// The arrow of the section view is dragged in an assembly, and what lies
/// behind it stays where it is.
#[test]
fn section_arrow_is_dragged_in_an_assembly() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    r.insert_block();
    r.insert_block();
    let was = r.pose(1);
    let tip = crate::evaluate::section_for_tests(r.cad(), true).unwrap();
    // The arrow is along the view: from the side, it can be dragged.
    r.0.resource_mut::<ViewInfo>().rot = Quat::from_rotation_y(0.9);
    r.at(tip);
    r.frame();
    assert!(r.cad().eval.section.as_ref().unwrap().hot);
    r.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    r.frame();
    r.at(tip + DVec3::Z * 6.0);
    r.frame();
    r.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
    r.frame();
    let s = r.cad().eval.section.as_ref().unwrap();
    assert!((s.offset.abs() - 6.0).abs() < 0.2 && s.drag.is_none(), "{}", s.offset);
    assert_eq!(r.pose(1), was);
    // With a finger, the arrow is something to drag, and it is found from
    // farther away.
    let p = crate::touch::place(r.cad());
    assert!(p.handles && p.drags && !p.aims);
}

/// The rollback bar dragged snaps to the gap before the first row whose
/// middle is below the pointer, or after the last row.
#[test]
fn rollback_bar_snaps_between_rows() {
    let row = |i: usize, top: f32| (i, bevy_egui::egui::Rect::from_min_size(bevy_egui::egui::pos2(0., top), bevy_egui::egui::vec2(200., 20.)));
    // Features 0, 2 and 5 are top-level rows (the others under them).
    let rows = [row(0, 0.), row(2, 20.), row(5, 47.)];
    assert_eq!(crate::ui::rollback_target(&rows, 5., 7), (0, -3.));
    assert_eq!(crate::ui::rollback_target(&rows, 25., 7), (2, 20.));
    assert_eq!(crate::ui::rollback_target(&rows, 40., 7), (5, 43.5));
    assert_eq!(crate::ui::rollback_target(&rows, 90., 7), (7, 71.));
}

/// Issue 13: the Plane command on a sketch line tangent to a cylinder, with
/// what is clicked in the view.
#[test]
fn plane_on_a_sketch_line() {
    use mendy_document::extra::{Extra, GeoRef, PointRef};
    use mendy_document::planes::PlaneRel;
    let mut r = Rig::new();
    let mut s = Sketch::new();
    let c = s.add_point(DVec2::ZERO);
    s.add_entity(EntityKind::Circle { center: c, radius: 10.0 }, false);
    let s = r.cad().doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    r.cad().doc.add_feature(FeatureKind::Extrude { sketch: s, cut: false, params: ExtrudeParams { depth: 30.0, ..Default::default() } });
    r.cad().needs_rebuild = true;
    r.step();
    let top = r.cad().out.faces.iter().find(|f| f.planar && f.normal.z > 0.9).unwrap().face_ref();
    let mut s = Sketch::new();
    let (a, b) = (s.add_point(DVec2::new(10., -15.)), s.add_point(DVec2::new(10., 15.)));
    let l = s.add_line(a, b, false);
    let t = r.cad().doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Face(top), sketch: s });
    r.cad().needs_rebuild = true;
    r.step();
    r.cad().selection.clear();
    let plane = |r: &mut Rig| match &r.cad().pm.as_ref().expect("the command is open").draft {
        FeatureKind::Extra(Extra::PlaneThrough { refs, rels, .. }) => (refs.clone(), rels.clone()),
        k => panic!("{k:?}"),
    };
    let state = |r: &mut Rig| {
        let k = r.cad().pm.as_ref().unwrap().draft.clone();
        crate::extra_ui::plane_state(r.cad(), &k)
    };
    commands::start_command(r.cad(), CadCmd::RefPlane);
    r.step();
    assert!(plane(&mut r).0.is_empty());
    // The line, then its end: square to it there.
    r.click(10., 8., 30.);
    assert_eq!(plane(&mut r).0, [GeoRef::Line(AxisRef::Sketch(t, l))]);
    r.click(10., 15., 30.);
    assert_eq!(plane(&mut r).0[1], GeoRef::Point(PointRef::Sketch(t, b)));
    let f = state(&mut r).unwrap().unwrap();
    assert!(f.normal().y.abs() > 1.0 - 1e-9 && (f.origin.y - 15.0).abs() < 1e-9, "{f:?}");
    assert_eq!(crate::extra_ui::point_marks(r.cad()).iter().filter(|p| !p.1).count(), 1);
    r.step();
    assert!(r.cad().pm.as_ref().unwrap().error.is_none() && !r.cad().split_edges.is_empty(), "shown before it is made");
    commands::commit_pm(r.cad());
    r.step();
    let made = r.cad().doc.features.last().unwrap().id;
    let o = &r.cad().out;
    assert!(o.errors.is_empty() && o.frames[&made].normal().y.abs() > 1.0 - 1e-9 && (o.frames[&made].origin.y - 15.0).abs() < 1e-9);
    // A second one: the round edge is picked too (planes are not in its way).
    r.cad().doc.set_visible(t, false);
    r.cad().doc.set_visible(made, false);
    r.cad().show_ref_planes = false;
    commands::start_command(r.cad(), CadCmd::RefPlane);
    r.step();
    r.click(-10., 0., 30.);
    assert!(matches!(plane(&mut r).0[..], [GeoRef::Edge(_)]), "{:?}", plane(&mut r));
    assert!(state(&mut r).unwrap().unwrap().normal().z.abs() > 1.0 - 1e-9);
    // Picked again it is taken out; the face on top, and the wall.
    r.click(-10., 0., 30.);
    assert!(plane(&mut r).0.is_empty());
    r.click(3., 3., 30.);
    assert!(matches!(plane(&mut r).0[..], [GeoRef::Plane(PlaneRef::Face(_))]));
    assert!((state(&mut r).unwrap().unwrap().origin.z - 40.0).abs() < 1e-6, "10 off it");
    // Tangent to the wall, and parallel to the Right plane once told so.
    commands::cancel_pm(r.cad());
    commands::start_command(r.cad(), CadCmd::RefPlane);
    let wall = r.cad().out.faces.iter().position(|f| f.axis.is_some()).unwrap();
    commands::pm_pick(r.cad(), Sel::Face(wall));
    assert!(state(&mut r).unwrap().is_err(), "not enough yet");
    commands::pm_pick(r.cad(), Sel::Plane(StdPlane::Right));
    assert!(state(&mut r).unwrap().unwrap().normal().y.abs() > 1.0 - 1e-9);
    if let FeatureKind::Extra(Extra::PlaneThrough { rels, .. }) = &mut r.cad().pm.as_mut().unwrap().draft {
        rels[1] = Some(PlaneRel::Parallel);
    }
    let f = state(&mut r).unwrap().unwrap();
    assert!(f.normal().x.abs() > 1.0 - 1e-9 && (f.origin.x.abs() - 10.0).abs() < 1e-6, "{f:?}");
    // A selected sketch of one line is that line.
    commands::cancel_pm(r.cad());
    r.cad().selection = vec![Sel::Feature(t)];
    commands::start_command(r.cad(), CadCmd::RefPlane);
    assert_eq!(plane(&mut r).0, [GeoRef::Line(AxisRef::Sketch(t, l))]);
}

/// Issue 14: with Num Lock off the Del of the number pad is Delete, and its
/// Enter is Enter; with Num Lock on it types a point.
#[test]
fn number_pad_keys() {
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, KeyboardInput};
    let mut r = Rig::new();
    r.block();
    r.cad().home = false;
    r.0.init_resource::<Messages<KeyboardInput>>();
    let send = |r: &mut Rig, key_code: KeyCode, logical_key: Key, state: ButtonState| {
        r.0.resource_mut::<Messages<KeyboardInput>>().clear();
        r.0.write_message(KeyboardInput { key_code, logical_key, state, text: None, repeat: false, window: bevy::prelude::Entity::PLACEHOLDER });
        r.0.run_system_once(crate::part_mode::keypad).unwrap();
    };
    let just = |r: &mut Rig, k: KeyCode| r.0.resource::<ButtonInput<KeyCode>>().just_pressed(k);
    send(&mut r, KeyCode::NumpadDecimal, Key::Character(".".into()), ButtonState::Pressed);
    assert!(!just(&mut r, KeyCode::Delete));
    send(&mut r, KeyCode::NumpadEnter, Key::Enter, ButtonState::Pressed);
    assert!(just(&mut r, KeyCode::Enter));
    r.0.resource_mut::<ButtonInput<KeyCode>>().reset_all();
    // It deletes what is selected, as the other Delete does.
    let last = r.cad().doc.features.last().unwrap().id;
    r.cad().selection = vec![Sel::Feature(last)];
    send(&mut r, KeyCode::NumpadDecimal, Key::Delete, ButtonState::Pressed);
    assert!(just(&mut r, KeyCode::Delete));
    r.0.run_system_once(crate::part_mode::shortcuts).unwrap();
    assert_eq!(r.cad().confirm_delete.clone().expect("Confirm Delete").ids, vec![last]);
    send(&mut r, KeyCode::NumpadDecimal, Key::Character(".".into()), ButtonState::Released);
    assert!(!r.0.resource::<ButtonInput<KeyCode>>().pressed(KeyCode::Delete));
}

/// Isolate in a part: only the body picked is left, and leaving it shows
/// what was shown before, not everything.
#[test]
fn isolate_bodies_and_exit() {
    let mut r = Rig::new();
    let mut d = Document::new("Three");
    for x in [0.0, 30.0, 60.0] {
        let mut s = Sketch::new();
        let p: Vec<_> = [(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (0.0, 10.0)].into_iter().map(|(a, y)| s.add_point(DVec2::new(x + a, y))).collect();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
        let id = d.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
        d.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
    }
    r.cad().doc = d;
    r.cad().needs_rebuild = true;
    r.step();
    assert_eq!(r.cad().out.bodies.len(), 3);
    r.cad().set_hidden(|i| i == 2);
    assert!(!r.cad().is_isolated());
    r.cad().isolate(&[0]);
    assert!(r.cad().is_isolated());
    assert_eq!(r.cad().hidden, [false, true, true]);
    // Another one in its place: the way back is still the first.
    r.cad().isolate(&[1]);
    assert_eq!(r.cad().hidden, [true, false, true]);
    r.cad().exit_isolate();
    assert!(!r.cad().is_isolated());
    assert_eq!(r.cad().hidden, [false, false, true]);
    // Undo goes back into it, with its way out; redo out again.
    r.cad().undo();
    r.step();
    assert!(r.cad().is_isolated());
    assert_eq!(r.cad().hidden, [true, false, true]);
    r.cad().redo();
    r.step();
    assert!(!r.cad().is_isolated());
    assert_eq!(r.cad().hidden, [false, false, true]);
    // All shown again by hand: nothing is isolated any more.
    r.cad().isolate(&[0]);
    r.cad().set_hidden(|_| false);
    assert!(!r.cad().is_isolated());
}

#[test]
fn isolate_components_and_exit() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    for _ in 0..3 {
        r.insert_block();
    }
    let ids: Vec<u32> = r.cad().asm.as_ref().unwrap().a.comps.iter().map(|c| c.id).collect();
    let hidden = |r: &mut Rig| r.cad().asm.as_ref().unwrap().a.comps.iter().map(|c| c.hidden).collect::<Vec<_>>();
    crate::assembly::place(r.cad(), ids[2], None, None, None, Some(true), None);
    r.frame();
    assert!(!r.cad().is_isolated());
    crate::assembly::isolate(r.cad(), &ids[..1]);
    r.frame();
    assert!(r.cad().is_isolated());
    assert_eq!(hidden(&mut r), [false, true, true]);
    r.cad().exit_isolate();
    r.frame();
    assert!(!r.cad().is_isolated());
    assert_eq!(hidden(&mut r), [false, false, true]);
    // Shown again one by one: nothing is isolated any more.
    crate::assembly::isolate(r.cad(), &ids[1..]);
    assert!(r.cad().is_isolated());
    crate::assembly::place(r.cad(), ids[0], None, None, None, Some(false), None);
    assert!(!r.cad().is_isolated());
}

/// Issue #96: of the hidden components, those that are clicked are shown.
#[test]
fn show_hidden_components_one_by_one() {
    use crate::assembly::{exit_show_hidden, place, show_hidden, showing_hidden};
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    for _ in 0..3 {
        r.insert_block();
    }
    let ids: Vec<u32> = r.cad().asm.as_ref().unwrap().a.comps.iter().map(|c| c.id).collect();
    for (k, id) in ids.iter().enumerate() {
        place(r.cad(), *id, Some(DVec3::new(100.0 * k as f64, 0.0, 0.0)), None, None, None, None);
    }
    r.frame();
    let hidden = |r: &mut Rig| r.cad().asm.as_ref().unwrap().a.comps.iter().map(|c| c.hidden).collect::<Vec<_>>();
    let on = |r: &mut Rig, k: usize| {
        let b = r.cad().out.bodies[k].center;
        r.at(b);
        r.0.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        r.frame();
        r.0.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
        r.frame();
    };
    // None is hidden: it does not begin.
    show_hidden(r.cad());
    assert!(!showing_hidden(r.cad()));
    for id in &ids[1..] {
        place(r.cad(), *id, None, None, None, Some(true), None);
    }
    r.frame();
    assert_eq!(r.cad().hidden, [false, true, true]);
    let undos = r.cad().asm.as_ref().unwrap().undo_len();
    show_hidden(r.cad());
    r.frame();
    // The other way round in the picture; the assembly is as it was.
    assert_eq!((r.cad().hidden.clone(), hidden(&mut r)), (vec![true, false, false], vec![false, true, true]));
    // A click on what is not in the picture does nothing.
    on(&mut r, 0);
    assert_eq!(hidden(&mut r), [false, true, true]);
    on(&mut r, 1);
    assert_eq!(hidden(&mut r), [false, false, true]);
    assert!(showing_hidden(r.cad()) && r.cad().hidden == [true, true, false] && r.cad().selection.is_empty());
    assert_eq!(r.cad().asm.as_ref().unwrap().undo_len(), undos + 1);
    exit_show_hidden(r.cad());
    r.frame();
    assert!(!showing_hidden(r.cad()) && r.cad().hidden == [false, false, true]);
    r.cad().undo();
    r.frame();
    assert_eq!(r.cad().hidden, [false, true, true]);
    // The last one shown: over. Another command: over, too.
    show_hidden(r.cad());
    r.frame();
    on(&mut r, 1);
    on(&mut r, 2);
    r.frame();
    assert!(!showing_hidden(r.cad()) && r.cad().hidden == [false, false, false]);
    place(r.cad(), ids[2], None, None, None, Some(true), None);
    show_hidden(r.cad());
    r.frame();
    r.cad().in_drawing = true;
    r.frame();
    assert!(!showing_hidden(r.cad()));
    r.cad().in_drawing = false;
    show_hidden(r.cad());
    exit_show_hidden(r.cad());
    r.frame();
    assert!(r.cad().hidden == [false, false, true]);
}

/// The side panel folded away comes back for a command, and only for it.
#[test]
fn side_panel_folds_away() {
    use crate::side::{is_shown, shown, toggle};
    let mut cad = Cad::default();
    assert!(shown(&mut cad, false));
    toggle(&mut cad);
    assert!(!shown(&mut cad, false));
    // A command opens: there while it is.
    assert!(shown(&mut cad, true) && is_shown(&cad));
    assert!(!shown(&mut cad, false));
    // Folded away during the command: it stays so until the next one.
    assert!(shown(&mut cad, true));
    toggle(&mut cad);
    assert!(!shown(&mut cad, true));
    assert!(!shown(&mut cad, false));
    assert!(shown(&mut cad, true));
    assert!(!shown(&mut cad, false));
    toggle(&mut cad);
    assert!(shown(&mut cad, false));
}

/// Transparent components are clicked through, unless Shift is held or
/// nothing is behind them; Select Other lists the faces behind (#15, #18).
#[test]
fn transparent_components_and_select_other() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.insert_block();
    r.insert_block();
    let ids: Vec<u32> = r.cad().asm.as_ref().unwrap().a.comps.iter().map(|c| c.id).collect();
    crate::assembly::place(r.cad(), ids[1], Some(DVec3::new(0., 0., 20.)), None, None, None, None);
    r.frame();
    let vi = ViewInfo { target: Vec3::new(10., 5., 0.), rot: Quat::IDENTITY, scale: 0.1, eye: None, viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true, reach: 1.0 };
    // The one nearer the eye is made transparent.
    let near = if vi.depth(Vec3::new(10., 5., 22.5)) < vi.depth(Vec3::new(10., 5., 2.5)) { ids[1] } else { ids[0] };
    let far = if near == ids[1] { ids[0] } else { ids[1] };
    crate::assembly::set_transparent(r.cad(), near, true);
    r.frame();
    let s = vi.to_screen(Vec3::new(10., 5., 2.5));
    let owner = |r: &mut Rig| {
        let f = crate::view::pick_face(r.cad(), &vi, s).expect("a face").0;
        r.cad().asm.as_ref().unwrap().comp_of(&Sel::Face(f)).unwrap()
    };
    assert_eq!(owner(&mut r), far, "clicked through");
    r.cad().shift_pick = true;
    assert_eq!(owner(&mut r), near, "Shift picks it");
    r.cad().shift_pick = false;
    // Every face under the cursor, nearest first.
    let faces = crate::view::faces_under(r.cad(), &vi, s);
    assert!(faces.len() >= 4, "{faces:?}");
    let comp = |r: &mut Rig, f: usize| r.cad().asm.as_ref().unwrap().comp_of(&Sel::Face(f)).unwrap();
    assert_eq!(comp(&mut r, faces[0]), near);
    assert_eq!(comp(&mut r, *faces.last().unwrap()), far);
    assert!(crate::select::face_name(r.cad(), faces[0]).starts_with("Face (Plane) @ "), "{}", crate::select::face_name(r.cad(), faces[0]));
    // Chosen there: selected as a click would.
    crate::assembly::pick_other(r.cad(), Sel::Face(faces[2]));
    assert_eq!(r.cad().selection, vec![Sel::Face(faces[2])]);
    // Nothing behind it: the transparent one is picked.
    crate::assembly::place(r.cad(), far, None, None, None, Some(true), None);
    r.frame();
    assert_eq!(owner(&mut r), near, "alone, it is picked");
}

/// The status bar measures what is selected (#17).
#[test]
fn selection_measured_in_the_status_bar() {
    let mut r = Rig::new();
    r.block();
    let out = r.cad().out.clone();
    let len = |e: &mendy_kernel::EdgeInfo| e.fine.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let long = out.edges.iter().position(|e| (len(e) - 40.).abs() < 1e-6).unwrap();
    let short = out.edges.iter().position(|e| (len(e) - 10.).abs() < 1e-6).unwrap();
    r.cad().selection = vec![Sel::Edge(long)];
    assert_eq!(crate::evaluate::quick(r.cad()).unwrap(), "Length: 40 mm");
    r.cad().selection = vec![Sel::Edge(long), Sel::Edge(short)];
    assert_eq!(crate::evaluate::quick(r.cad()).unwrap(), "Angle: 90°");
    let top = out.faces.iter().position(|f| f.planar && f.normal.z > 0.9).unwrap();
    let bottom = out.faces.iter().position(|f| f.planar && f.normal.z < -0.9).unwrap();
    r.cad().selection = vec![Sel::Face(top)];
    let t = crate::evaluate::quick(r.cad()).unwrap();
    assert!(t.starts_with("Area: 800") && t.contains("Perimeter: 120 mm"), "{t}");
    r.cad().selection = vec![Sel::Face(top), Sel::Face(bottom)];
    assert_eq!(crate::evaluate::quick(r.cad()).unwrap(), "Normal Distance: 10 mm");
    r.cad().selection.clear();
    assert!(crate::evaluate::quick(r.cad()).is_none());
}

/// Curved edges that are neither lines nor arcs (involute teeth) are
/// converted as splines, which follow the model (#16).
#[test]
fn spline_edges_are_converted_and_followed() {
    let mut r = Rig::new();
    r.front_sketch();
    {
        let sk = r.cad().active_sketch_mut().unwrap();
        let pts: Vec<usize> = [(15., 0.), (10., 12.), (-8., 13.), (-15., 0.), (-9., -12.), (9., -11.)].into_iter().map(|(x, y)| sk.add_point(DVec2::new(x, y))).collect();
        sk.add_spline(pts, true, false);
    }
    r.extrude();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    r.sketch_on_top_face();
    r.tool(SketchTool::Convert);
    r.click(5., 3., 10.);
    r.key(KeyCode::Enter);
    let splines = |r: &mut Rig| r.sk().live_entities().filter(|(_, e)| e.converted.is_some() && matches!(e.kind, EntityKind::Spline { .. })).count();
    assert!(splines(&mut r) >= 1, "{:?}", r.cad().status);
    r.extrude();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    let v = r.cad().out.volume;
    // The base grows taller: the converted spline follows it up.
    if let FeatureKind::Extrude { params, .. } = &mut r.cad().doc.features[1].kind {
        params.depth = 15.;
    }
    r.cad().needs_rebuild = true;
    r.step();
    assert!(r.cad().out.errors.is_empty(), "{:?}", r.cad().out.errors);
    assert!((r.cad().out.volume - v * 1.25).abs() < v * 0.01, "{} vs {}", r.cad().out.volume, v * 1.25);
}

/// The angle between two lines that is measured is the one the label lies
/// in (#19), whichever way the lines were drawn, and it drives as shown.
#[test]
fn an_angle_is_measured_where_its_label_is() {
    for (way1, way2) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut s = Sketch::new();
        let o = s.add_point(DVec2::ZERO);
        let p = s.add_point(DVec2::new(40., 0.));
        let q = s.add_point(DVec2::from_angle(50f64.to_radians()) * 40.0);
        let line = |s: &mut Sketch, a: usize, b: usize, back: bool| if back { s.add_line(b, a, false) } else { s.add_line(a, b, false) };
        let l1 = line(&mut s, o, p, way1);
        let l2 = line(&mut s, o, q, way2);
        for (at, want) in [(25f64, 50f64), (115., 130.), (205., 50.), (295., 130.)] {
            let label = DVec2::from_angle(at.to_radians()) * 15.0;
            for picks in [[Sel::SkEntity(l1), Sel::SkEntity(l2)], [Sel::SkEntity(l2), Sel::SkEntity(l1)]] {
                let c = sketch_mode::dim_for(&s, &picks, label).unwrap();
                let v = c.display_value().unwrap();
                assert!((v - want).abs() < 1e-9, "{way1} {way2} at {at}: {v}");
                // The arc is drawn there as well.
                let g = crate::scene::dim_geometry(&s, &c, label).unwrap();
                assert!(g.lines.iter().any(|(a, b)| ((*a + *b) / 2.0).distance(label) < 1.0), "{way1} {way2} at {at}: the arc is elsewhere");
            }
        }
        // 130 made 100: the lines end up 80 apart.
        let c = sketch_mode::dim_for(&s, &[Sel::SkEntity(l1), Sel::SkEntity(l2)], DVec2::new(-5., 15.)).unwrap();
        s.add_constraint(Constraint::FixPoint(o, DVec2::ZERO), DVec2::ZERO);
        s.add_constraint(Constraint::FixPoint(p, DVec2::new(40., 0.)), DVec2::ZERO);
        let id = s.add_constraint(c, DVec2::new(-5., 15.));
        s.constraints[id].kind.set_display_value(100.0);
        assert!(s.solve());
        assert!((s.p(q).to_angle().to_degrees() - 80.0).abs() < 1e-6, "{}", s.p(q));
    }
    // Files from before say nothing of it, and neither do plain ones.
    let c: Constraint = serde_json::from_str(r#"{"Angle":{"l1":1,"l2":2,"value":0.5}}"#).unwrap();
    assert!(matches!(c, Constraint::Angle { flip: false, .. }));
    assert!(!serde_json::to_string(&c).unwrap().contains("flip"));
}

/// A dimension clicked while another's Modify box is open gives its value,
/// an angle only to an angle.
#[test]
fn modify_box_copies_a_clicked_dimension() {
    let mut s = Sketch::new();
    let p: Vec<usize> = [(0., 0.), (30., 0.), (30., 20.)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    let a = s.add_line(p[0], p[1], false);
    let b = s.add_line(p[1], p[2], false);
    s.add_constraint(Constraint::Distance { a: p[0], b: p[1], value: 30., orient: DistOrient::Aligned }, DVec2::ZERO);
    s.add_constraint(Constraint::Distance { a: p[1], b: p[2], value: 20., orient: DistOrient::Aligned }, DVec2::ZERO);
    let ang = s.add_constraint(Constraint::Angle { l1: a, l2: b, value: std::f64::consts::FRAC_PI_2, flip: false }, DVec2::ZERO);
    let dims: Vec<usize> = s.live_constraints().filter(|c| c.1.kind.is_dimension()).map(|c| c.0).collect();
    let (d30, d20) = (dims[0], dims[1]);
    assert_eq!(sketch_mode::copied_value(&s, d30, d20).as_deref(), Some("20"));
    assert_eq!(sketch_mode::copied_value(&s, d30, ang), None);
    assert_eq!(sketch_mode::copied_value(&s, ang, d20), None);
}

/// Issue #27: editing in place, the components around the part are seen
/// through, and clicked through too; Shift takes the one in front.
#[test]
fn the_part_edited_is_picked_through_the_ones_around_it() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    (0..3).for_each(|_| r.insert_block());
    // Blocks of 20 x 10 x 5: the second on top of the first, and over them
    // a third that is made transparent.
    let a = &mut r.cad().asm.as_mut().unwrap().a;
    a.comps[1].pose.t = DVec3::new(0., 0., 5.);
    a.comps[2].pose.t = DVec3::new(2., 2., 20.);
    a.comps[2].transparent = true;
    let id = a.comps[0].id;
    crate::assembly::open_comp(r.cad(), id, true);
    r.step();
    let height = |r: &mut Rig| r.cad().sketch.as_ref().expect("a sketch").frame.origin.z;
    r.cad().awaiting_sketch_plane = true;
    r.click(14., 6., 5.);
    assert!((height(&mut r) - 5.).abs() < 1e-9);
    // Convert: a click on what lies over the part takes the second block's
    // face, past the transparent one; it is lit before the click.
    r.step();
    r.tool(SketchTool::Convert);
    r.at(DVec3::new(14., 6., 10.));
    r.step();
    let top = |r: &mut Rig, v: &[usize]| v.iter().all(|i| r.cad().ghost.as_ref().unwrap().edges[*i].points.iter().all(|p| (p.z - 10.).abs() < 1e-6));
    let hot = r.cad().ghost_hot.clone();
    assert!(hot.len() == 4 && top(&mut r, &hot), "{hot:?}");
    r.click(14., 6., 10.);
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.ghost_convert, hot);
    // Its lower edges too: they lie on the upper ones in the sketch.
    let low: Vec<usize> = r.cad().ghost.as_ref().unwrap().edges.iter().enumerate().filter(|(_, e)| e.points.iter().all(|p| (p.z - 5.).abs() < 1e-6)).map(|e| e.0).collect();
    assert_eq!(low.len(), 4);
    r.cad().sketch.as_mut().unwrap().ts.ghost_convert.extend(low);
    r.key(KeyCode::Enter);
    let lines = r.cad().active_sketch().unwrap().live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. })).count();
    assert_eq!(lines, 4);
    commands::exit_sketch(r.cad(), false);
    r.step();
    // With Shift: the face in front, transparent or not.
    r.0.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ShiftLeft);
    r.cad().awaiting_sketch_plane = true;
    r.click(14., 6., 25.);
    assert!((height(&mut r) - 25.).abs() < 1e-9);
    r.0.resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::ShiftLeft);
}

/// Convert, editing in place: a face of another component, clicked away
/// from its edges, gives all of its edges (#16).
#[test]
fn a_face_of_another_component_converts_when_editing_in_place() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.insert_block();
    r.insert_block();
    r.cad().asm.as_mut().unwrap().a.comps[1].pose.t = DVec3::new(5., 3., 10.);
    let id = r.cad().asm.as_ref().unwrap().a.comps[0].id;
    crate::assembly::open_comp(r.cad(), id, true);
    r.step();
    r.cad().awaiting_sketch_plane = true;
    r.click(2., 8., 5.);
    r.step();
    r.tool(SketchTool::Convert);
    r.click(15., 8., 15.);
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.ghost_convert.len(), 4, "{}", r.cad().status);
    // Again: all of them let go.
    r.click(15., 8., 15.);
    assert!(r.cad().sketch.as_ref().unwrap().ts.ghost_convert.is_empty());
    r.click(15., 8., 15.);
    r.key(KeyCode::Enter);
    let lines = r.cad().active_sketch().unwrap().live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. })).count();
    assert_eq!(lines, 4);
}

/// A feature's command offers the values the last one was made with, but
/// never what it was made from.
#[test]
fn feature_values_are_offered_again() {
    let mut r = Rig::new();
    r.block();
    // The block was extruded 10 mm, the default: offered as it was.
    let base = r.cad().doc.features[0].id;
    let made = FeatureKind::Extrude { sketch: base, cut: false, params: ExtrudeParams { depth: 5.0, end: EndCondition::MidPlane, draft_deg: 2.0, draft_outward: true, merge: false, ..Default::default() } };
    crate::remember::keep(CadCmd::ExtrudeBoss, &made);
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    let FeatureKind::Extrude { sketch, params, .. } = r.cad().pm.as_ref().unwrap().draft.clone() else { panic!() };
    assert_eq!(sketch, commands::NO_SKETCH, "the sketch is picked anew");
    assert_eq!((params.depth, params.end), (5.0, EndCondition::MidPlane));
    assert_eq!((params.draft_deg, params.draft_outward), (0.0, false), "straight sides each time");
    assert!(params.merge, "Merge result starts on each time");
    commands::cancel_pm(r.cad());
    // Up To Surface needs its surface picked: not offered.
    let up = FeatureKind::Extrude { sketch: base, cut: true, params: ExtrudeParams { depth: 7.0, end: EndCondition::UpToSurface, ..Default::default() } };
    crate::remember::keep(CadCmd::ExtrudeCut, &up);
    commands::start_command(r.cad(), CadCmd::ExtrudeCut);
    let FeatureKind::Extrude { params, .. } = r.cad().pm.as_ref().unwrap().draft.clone() else { panic!() };
    assert_eq!((params.depth, params.end), (7.0, EndCondition::Blind));
    commands::cancel_pm(r.cad());
    // Flip side to cut starts off, whatever the last cut had.
    let flipped = FeatureKind::Extrude { sketch: base, cut: true, params: ExtrudeParams { flip_side: true, end: EndCondition::OffsetFromSurface, up_to_offset: 3.0, ..Default::default() } };
    crate::remember::keep(CadCmd::ExtrudeCut, &flipped);
    commands::start_command(r.cad(), CadCmd::ExtrudeCut);
    let FeatureKind::Extrude { params, .. } = r.cad().pm.as_ref().unwrap().draft.clone() else { panic!() };
    assert_eq!((params.flip_side, params.end, params.up_to_offset), (false, EndCondition::Blind, 0.0));
    commands::cancel_pm(r.cad());
    // A fillet made through its command: its radius, not its edges.
    commands::start_command(r.cad(), CadCmd::Fillet);
    let edge = r.cad().out.edges[0].edge_ref();
    if let Some(FeatureKind::Fillet { radius, edges, .. }) = r.cad().pm.as_mut().map(|p| &mut p.draft) {
        *radius = 3.5;
        edges.push(edge);
    }
    commands::commit_pm(r.cad());
    r.step();
    commands::start_command(r.cad(), CadCmd::Fillet);
    let FeatureKind::Fillet { radius, edges, .. } = r.cad().pm.as_ref().unwrap().draft.clone() else { panic!() };
    assert_eq!(radius, 3.5);
    assert!(edges.is_empty());
}

/// Opens the assemblies in MENDY_LOOK (split by ;) and tells how long that
/// took and which mates do not hold.
#[test]
#[ignore]
fn look_at_assemblies() {
    for path in std::env::var("MENDY_LOOK").unwrap_or_default().split(';').filter(|p| !p.is_empty()) {
        let mut r = Rig::new();
        let began = std::time::Instant::now();
        let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().into_owned();
        let file = crate::platform::Opened { pick: crate::platform::Pick::Part, name: name.clone(), path: Some(path.into()), text: std::fs::read_to_string(path).map_err(|e| e.to_string()), bytes: None };
        crate::assembly::opened(r.cad(), file);
        r.frame();
        let longest = r.build_frames().1;
        let cad = r.cad();
        let asm = cad.asm.as_ref().expect("an assembly");
        println!("LOOK {name}: {:.1} s, {} components, {} faces, volume {:.3}, {} errors, longest frame {longest} ms", began.elapsed().as_secs_f64(), asm.a.comps.len(), cad.out.faces.len(), cad.out.volume, asm.errors_for_tests().len());
        for (id, e) in asm.errors_for_tests().iter() {
            let what = asm.a.mates.iter().find(|m| m.id == *id).map_or("?".to_string(), |m| format!("{} {:?}", m.name, m.kind));
            println!("LOOK   {what}: {e}");
        }
        for (n, a, b) in asm.geoms_for_tests() {
            println!("GEOM {n}: {a:.4?} | {b:.4?}");
        }
    }
}

/// In a sketch a face of the model is selected as outside of one, and
/// Convert Entities takes what was selected before it.
#[test] fn faces_are_selected_in_a_sketch() {
    let mut r = Rig::new();
    r.block();
    r.click(5., 3., 10.);
    crate::ui::sketch_button(r.cad());
    r.step();
    r.tool(SketchTool::Select);
    r.at(DVec3::new(5., 3., 10.));
    r.step();
    assert!(matches!(r.cad().hover, Some(Sel::Face(_))), "{:?}", r.cad().hover);
    r.click(5., 3., 10.);
    assert!(matches!(r.cad().selection[..], [Sel::Face(_)]), "{:?}", r.cad().selection);
    // A box dragged from the face is a box still.
    r.drag(DVec3::new(5., 3., 10.), DVec3::new(9., 6., 10.));
    assert!(r.cad().selection.is_empty(), "{:?}", r.cad().selection);
    // Inside a contour it is the entities around it that are meant.
    r.tool(SketchTool::Circle);
    r.click(-10., 0., 10.);
    r.click(-6., 0.5, 10.);
    r.tool(SketchTool::Select);
    r.click(-10., 1., 10.);
    assert!(matches!(r.cad().selection[..], [Sel::SkEntity(_)]), "{:?}", r.cad().selection);
    r.click(5., 3., 10.);
    assert!(matches!(r.cad().selection[..], [Sel::Face(_)]), "{:?}", r.cad().selection);
    set_tool(r.cad(), SketchTool::Convert);
    r.step();
    let n = r.sk().live_entities().filter(|(_, e)| e.converted.is_some() && e.reference.is_none()).count();
    assert_eq!(n, 4, "the edges of the face");
    assert_eq!(r.cad().sketch.as_ref().unwrap().tool, SketchTool::Select);
}

/// A sketch shown while another is edited can be picked at once, and what
/// was picked before that stays picked.
#[test] fn a_sketch_shown_while_sketching_can_be_picked() {
    let mut r = Rig::new();
    let circle = |r: &mut Rig, x: f64| {
        r.front_sketch();
        let s = r.cad().active_sketch_mut().unwrap();
        let center = s.add_point(DVec2::new(x, 0.));
        s.add_entity(EntityKind::Circle { center, radius: 4. }, false);
        commands::exit_sketch(r.cad(), true);
        r.step();
        r.cad().doc.features.last().unwrap().id
    };
    let first = circle(&mut r, -20.);
    circle(&mut r, 20.);
    r.cad().doc.set_visible(first, false);
    r.front_sketch();
    let offered = |r: &mut Rig| r.cad().out.edges.iter().filter(|e| e.solid == usize::MAX).count();
    assert_eq!(offered(&mut r), 1);
    r.tool(SketchTool::Convert);
    r.click(24., 0., 0.);
    r.click(-16., 0., 0.);
    assert_eq!(r.cad().sketch.as_ref().unwrap().ts.convert.len(), 1);
    r.cad().doc.set_visible(first, true);
    commands::offer_sketches(r.cad());
    assert_eq!(offered(&mut r), 2);
    r.click(-16., 0., 0.);
    r.key(KeyCode::Enter);
    let mut at: Vec<f64> = r.sk().live_entities().filter_map(|(_, e)| match e.kind { EntityKind::Circle { center, .. } => Some(center), _ => None }).collect::<Vec<_>>().into_iter().map(|c| r.sk().p(c).x).collect();
    at.sort_by(f64::total_cmp);
    assert!(at.len() == 2 && (at[0] + 20.).abs() < 0.05 && (at[1] - 20.).abs() < 0.05, "{at:?}");
    r.cad().doc.set_visible(first, false);
    commands::offer_sketches(r.cad());
    assert_eq!(offered(&mut r), 1);
}

/// Zoom to Fit centers the part, not the origin its sketch is drawn from.
#[test] fn zoom_to_fit_centers_a_part_far_from_the_origin() {
    let mut r = Rig::new();
    r.front_sketch();
    {
        let s = r.cad().active_sketch_mut().unwrap();
        let p: Vec<_> = [(300., 200.), (340., 200.), (340., 220.), (300., 220.)].iter().map(|(x, y)| s.add_point(DVec2::new(*x, *y))).collect();
        for i in 0..4 { s.add_line(p[i], p[(i + 1) % 4], false); }
        s.add_line(ORIGIN, p[0], true);
    }
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    r.step();
    commands::commit_pm(r.cad());
    r.step();
    let depth = { let (a, b) = r.cad().out.bbox.unwrap(); b.z - a.z };
    let near = |r: &mut Rig, why: &str| {
        let (t, _) = crate::part_mode::scene_fit(r.cad(), Quat::IDENTITY, Vec2::new(1000., 800.)).unwrap();
        assert!(t.distance(Vec3::new(320., 210., depth as f32 * 0.5)) < 1e-2, "{why}: {t}");
    };
    near(&mut r, "the sketch used up");
    let id = r.cad().doc.features[0].id;
    r.cad().doc.set_visible(id, true);
    near(&mut r, "the sketch shown");
    commands::start_sketch(r.cad(), PlaneRef::Std(StdPlane::Front), AfterSketch::None);
    r.step();
    near(&mut r, "in a new sketch");
}

/// A sketch selected in the tree shows its dimensions with their numbers, a
/// feature its own and those of its sketch; changed there, the model follows.
#[test] fn a_selected_sketch_shows_its_dimensions() {
    let mut r = Rig::new();
    r.block();
    let (sketch, boss) = (r.cad().doc.features[0].id, r.cad().doc.features[1].id);
    r.cad().selection.clear();
    r.cad().home = false;
    let texts = |r: &mut Rig| { let mut v: Vec<String> = crate::dim_tags::shown_now(r.cad()).into_iter().map(|x| x.1).collect(); v.sort(); v };
    assert!(texts(&mut r).is_empty());
    r.cad().hover = Some(Sel::Feature(sketch));
    assert_eq!(texts(&mut r), ["20", "40"]);
    r.cad().hover = None;
    r.cad().selection = vec![Sel::Feature(sketch)];
    assert_eq!(texts(&mut r), ["20", "40"]);
    r.cad().selection = vec![Sel::Feature(boss)];
    assert_eq!(texts(&mut r), ["10", "20", "40"]);
    let key = crate::dim_tags::shown_now(r.cad()).into_iter().find(|x| x.1 == "40").unwrap().0;
    let d = r.cad().doc.dims().into_iter().find(|d| d.key == key).unwrap();
    assert!(crate::drawing::ui::set_dimension(r.cad(), &d, "50"));
    r.step();
    r.vol(10000.);
    assert!(r.cad().is_selected(Sel::Feature(boss)), "what is selected stays so");
    assert_eq!(texts(&mut r), ["10", "20", "50"]);
    // Not over a sketch that is edited.
    commands::edit_sketch(r.cad(), sketch);
    r.step();
    assert!(texts(&mut r).is_empty());
}

/// Export in the menu of a body: only that one goes into the file.
#[test]
fn one_body_exported() {
    use commands::Format;
    let mut r = Rig::new();
    let mut doc = block_part();
    doc.name = "Block".into();
    let mut s = Sketch::new();
    let p: Vec<_> = [(50.0, 0.0), (60.0, 0.0), (60.0, 10.0), (50.0, 10.0)].into_iter().map(|(x, y)| s.add_point(DVec2::new(x, y))).collect();
    for i in 0..4 {
        s.add_line(p[i], p[(i + 1) % 4], false);
    }
    let id = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    doc.add_feature(FeatureKind::Extrude { sketch: id, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
    r.cad().doc = doc;
    r.cad().needs_rebuild = true;
    r.step();
    assert_eq!(r.cad().out.bodies.len(), 2);
    let small = (0..2).find(|b| r.cad().out.bodies[*b].center.x > 49.0).unwrap();
    let (name, bodies) = (r.cad().body_name(small), [small]);
    assert_eq!(commands::export_name(r.cad(), Some(&bodies)), format!("Block-{name}"));
    assert_eq!(commands::export_name(r.cad(), Some(&[0, 1])), "Block-2 bodies");
    let write = |f: Format, only: Option<&[usize]>| commands::export_bytes_of(r.0.get_resource::<Cad>().unwrap(), &r.0.get_non_send::<KernelRes>().unwrap().0, f, only).unwrap();
    let count = |f: Format, only: Option<&[usize]>, what: &str| String::from_utf8_lossy(&write(f, only)).matches(what).count();
    for (f, what) in [(Format::Step, "MANIFOLD_SOLID_BREP("), (Format::Obj, "\no "), (Format::Ifc, "IFCBUILDINGELEMENTPROXY(")] {
        assert_eq!((count(f, None, what), count(f, Some(&bodies), what)), (2, 1), "{f:?}");
    }
    // GLB: what is hidden is left out, unless it is asked for.
    let nodes = |r: &Rig, only: Option<&[usize]>| {
        let b = commands::export_bytes_of(r.0.get_resource::<Cad>().unwrap(), &r.0.get_non_send::<KernelRes>().unwrap().0, Format::Glb, only).unwrap();
        let n = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
        let v: serde_json::Value = serde_json::from_slice(&b[20..20 + n]).unwrap();
        (v["nodes"].as_array().unwrap().iter().skip(1).map(|n| n["name"].as_str().unwrap().to_string()).collect::<Vec<_>>(), v["materials"].as_array().unwrap().len())
    };
    assert_eq!((nodes(&r, None).0.len(), nodes(&r, None).1), (2, 1));
    assert_eq!(nodes(&r, Some(&bodies)).0, [name.clone()]);
    let was = std::mem::replace(&mut r.cad().hidden, (0..2).map(|b| b != small).collect());
    assert_eq!(nodes(&r, None).0, [name.clone()]);
    r.cad().hidden = was;
    let write = |f: Format, only: Option<&[usize]>| commands::export_bytes_of(r.0.get_resource::<Cad>().unwrap(), &r.0.get_non_send::<KernelRes>().unwrap().0, f, only).unwrap();
    // Triangles of the small block alone: twelve of them, from x 50 to 60.
    let stl = write(Format::Stl, Some(&bodies));
    let number = |at: usize| f32::from_le_bytes(stl[at..at + 4].try_into().unwrap());
    let n = u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize;
    assert_eq!((n, stl.len()), (12, 84 + 12 * 50));
    assert!((0..n * 3).all(|k| { let x = number(84 + (k / 3) * 50 + 12 + (k % 3) * 12); (49.99..=60.01).contains(&x) }));
    assert!(write(Format::ThreeMf, Some(&bodies)).len() < write(Format::ThreeMf, None).len());
}

/// A study as the user makes it: faces clicked into a fixture and a load,
/// solved, shown, and old once the part is not the same.
#[test] fn simulation_study() {
    use crate::sim::{self, Field, Found};
    use mendy_document::simulation::*;
    let ctx = bevy_egui::egui::Context::default();
    let wait = |r: &mut Rig| {
        let mut n = 0;
        while r.cad().sim.busy() && n < 60_000 {
            std::thread::sleep(std::time::Duration::from_millis(1));
            sim::frame(&ctx, r.cad());
            n += 1;
        }
        assert_eq!(r.cad().sim.error, None);
    };
    let mut r = Rig::new();
    r.block();
    let end = |r: &mut Rig, x: f64| {
        let f = r.cad().out.faces.iter().position(|f| f.planar && (f.center.x - x).abs() < 1e-6).unwrap();
        r.cad().selection = vec![Sel::Face(f)];
        sim::frame(&ctx, r.cad());
    };
    sim::new_study(r.cad(), StudyKind::Static);
    sim::run(r.cad(), false);
    assert!(r.cad().sim.error.as_ref().unwrap().contains("material"));
    r.cad().doc.material = Some("Plain Carbon Steel".into());
    sim::start(r.cad(), What::Fixed);
    // Nothing picked: it stays open and says so.
    sim::accept(r.cad());
    assert!(r.cad().sim.edit.as_ref().unwrap().error.is_some());
    end(&mut r, -20.0);
    assert_eq!(sim::lit(r.cad()).len(), 1);
    // Clicked again: out again.
    end(&mut r, -20.0);
    assert!(sim::lit(r.cad()).is_empty());
    end(&mut r, -20.0);
    sim::accept(r.cad());
    sim::start(r.cad(), What::Force { newtons: 800.0, toward: Toward::X, reverse: false, each: false });
    end(&mut r, 20.0);
    sim::accept(r.cad());
    assert_eq!(r.cad().doc.studies[0].items.len(), 2);
    sim::run(r.cad(), false);
    wait(&mut r);
    assert!(sim::fresh(r.cad()) && r.cad().sim.field == Some(Field::Mises));
    let o = r.cad().sim.outcome.clone().unwrap();
    let Found::Static(a) = &o.found else { panic!() };
    assert!((a.reactions[0].x + 800.0).abs() < 0.5, "{:?}", a.reactions);
    // 800 N over 200 mm2, 40 mm long.
    let far = a.moves[0].iter().map(|u| u.x).fold(0.0, f64::max);
    let want = 800.0 / 200.0 * 40.0 / (mechanics("Plain Carbon Steel").unwrap().elastic * 1e3);
    assert!((far / want - 1.0).abs() < 0.03, "{far} {want}");
    assert!(o.says[0].starts_with("It holds"), "{:?}", o.says);
    assert!(sim::model(r.cad()).is_some() && sim::lines(r.cad()).is_some_and(|l| l.len() > 12));
    // Loads that come and go: endless at 4 MPa, not at a hundred times that.
    r.cad().doc.studies[0].fatigue = Some(Fatigue { reversed: true, finish: 2 });
    for (n, lasts) in [(800.0, true), (30_000.0, false)] {
        r.cad().doc.studies[0].items[1].what = What::Force { newtons: n, toward: Toward::X, reverse: false, each: false };
        sim::run(r.cad(), false);
        wait(&mut r);
        let o = r.cad().sim.outcome.clone().unwrap();
        println!("{:?}", o.says);
        assert_eq!(o.says.last().unwrap().contains("for ever"), lasts, "{:?}", o.says);
        r.cad().sim.show(Field::Life);
        assert!(sim::model(r.cad()).is_some());
    }
    // Written with the part, and read again.
    let back = Document::from_json(&r.cad().doc.to_json()).unwrap();
    assert_eq!(back.studies, r.cad().doc.studies);
    // Another load: what was found is old.
    r.cad().doc.studies[0].items[1].what = What::Force { newtons: 9.0, toward: Toward::X, reverse: false, each: false };
    assert!(!sim::fresh(r.cad()));
    for (k, w) in [(StudyKind::Frequency, None), (StudyKind::Buckling, Some(What::Force { newtons: 800.0, toward: Toward::X, reverse: true, each: false })), (StudyKind::Thermal, Some(What::Convection { w_m2k: 10.0, air: 25.0 }))] {
        sim::new_study(r.cad(), k);
        sim::start(r.cad(), if k == StudyKind::Thermal { What::Temperature { celsius: 100.0 } } else { What::Fixed });
        end(&mut r, -20.0);
        sim::accept(r.cad());
        if let Some(w) = w {
            sim::start(r.cad(), w);
            end(&mut r, 20.0);
            sim::accept(r.cad());
        }
        sim::run(r.cad(), false);
        wait(&mut r);
        let o = r.cad().sim.outcome.clone().unwrap();
        println!("{k:?}: {:?} {:?}", o.says, o.notes);
        assert!(sim::model(r.cad()).is_some());
    }
}

/// So it does when the command came first and its sketch after.
#[test] fn the_grid_stays_when_the_command_asked_for_the_sketch() {
    use crate::view_aids::grid_plane;
    let mut r = Rig::new();
    let mut held = None;
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    r.step();
    r.click(10., 10., 0.);
    r.tool(SketchTool::CornerRect);
    r.click(0., 0., 0.);
    r.click(20., 10., 0.);
    let on = grid_plane(r.cad(), &mut held);
    commands::exit_sketch(r.cad(), true);
    r.step();
    assert!(r.cad().sketch.is_none() && r.cad().pm.is_some());
    assert_eq!(grid_plane(r.cad(), &mut held), on);
}

/// The floor grid stays on the sketch while a feature is made of it, and goes
/// back under the model once that is done.
#[test] fn the_grid_stays_while_a_feature_is_made() {
    use crate::view_aids::grid_plane;
    let mut r = Rig::new();
    let mut held = None;
    r.front_sketch();
    r.tool(SketchTool::CornerRect);
    r.click(-20., 5., 0.);
    r.click(20., 25., 0.);
    let front = grid_plane(r.cad(), &mut held);
    assert!(front.3.z.abs() > 0.99, "{front:?}");
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    for _ in 0..3 {
        r.step();
        assert!(r.cad().sketch.is_none() && r.cad().pm.is_some());
        assert_eq!(grid_plane(r.cad(), &mut held), front);
    }
    // Turned on only now, it finds the sketch as well.
    assert_eq!(grid_plane(r.cad(), &mut None), front);
    // Cancel goes back into the sketch, OK to the floor.
    commands::cancel_pm(r.cad());
    r.step();
    assert!(r.cad().sketch.is_some());
    assert_eq!(grid_plane(r.cad(), &mut held), front);
    commands::start_command(r.cad(), CadCmd::ExtrudeBoss);
    r.step();
    commands::ok_pm(r.cad());
    r.step();
    assert!(r.cad().pm.is_none());
    let floor = grid_plane(r.cad(), &mut held);
    assert!(floor.3.y.abs() > 0.99 && (floor.0.y - 5.0).abs() < 0.5, "{floor:?}");
    // A command on the finished part leaves it on the floor, and still.
    let id = r.cad().doc.features.last().unwrap().id;
    commands::edit_feature(r.cad(), id);
    r.step();
    assert_eq!(grid_plane(r.cad(), &mut held), floor);
}

/// Clamps go where they are put, X along an edge, and a second setup is the
/// other side of the first.
#[test] fn cam_fixtures_and_orientations() {
    use crate::cam::{self, What};
    use mendy_document::cam::{HoldKind, SetupKind, Stock};
    let ctx = bevy_egui::egui::Context::default();
    let mut r = Rig::new();
    r.block();
    r.cad().home = false;
    r.cad().cm_tab = crate::state::CmTab::Cam;
    cam::new_setup(r.cad(), SetupKind::Mill);
    // An edge along the other side: X follows it.
    let of = |r: &mut Rig| { let c = r.cad(); let e = c.cam.edit.as_ref().unwrap(); cam::frame_of(c, &e.cam, e.cam.setups.len() - 1).0.axes };
    let before = of(&mut r);
    let edge = r.cad().out.edges.iter().position(|e| { let e = e.edge_ref(); let d = (e.b - e.a).normalize(); d.dot(before.y_axis).abs() > 0.999 }).unwrap();
    r.cad().selection = vec![Sel::Edge(edge)];
    cam::frame(&ctx, r.cad());
    assert!(of(&mut r).x_axis.dot(before.y_axis).abs() > 0.999 && cam::lit(r.cad()).1 == vec![edge]);
    r.cad().selection = vec![Sel::Edge(edge)];
    cam::frame(&ctx, r.cad());
    assert_eq!(of(&mut r), before);
    cam::accept(r.cad());
    // A strap, put at the front.
    cam::new_hold(r.cad(), HoldKind::Clamp);
    let c = r.cad().cam.edit.clone().unwrap();
    let (_, b) = cam::frame_of(r.cad(), &c.cam, 0);
    let mut h = c.cam.setups[0].holds[0].clone();
    let front = glam::DVec2::new((b.lo.x + b.hi.x) / 2.0, b.lo.y + 3.0);
    cam::put_hold(&mut h, &b, front);
    assert_eq!(h.turned, 270.0);
    r.cad().cam.edit.as_mut().unwrap().cam.setups[0].holds[0] = h;
    cam::accept(r.cad());
    // The jaws press on the side that is clicked.
    cam::new_hold(r.cad(), HoldKind::Vise);
    for (x, turned) in [(before.x_axis, 90.0), (before.y_axis, 0.0)] {
        let f = r.cad().out.faces.iter().position(|f| f.normal.dot(x) > 0.999).unwrap();
        r.cad().selection = vec![Sel::Face(f)];
        cam::frame(&ctx, r.cad());
        let e = r.cad().cam.edit.as_ref().unwrap();
        assert!((e.cam.setups[0].holds[1].turned - turned).abs() < 1e-6, "{:?}", e.cam.setups[0].holds[1]);
    }
    cam::accept(r.cad());
    assert_eq!(r.cad().doc.cam.as_ref().unwrap().setups[0].holds.len(), 2);
    cam::new_opposite(r.cad(), 0);
    let s = r.cad().cam.edit.as_ref().unwrap().cam.setups[1].clone();
    assert!(s.stock == Stock::Before && of(&mut r).z_axis.distance(-before.z_axis) < 1e-9);
    assert!(matches!(r.cad().cam.edit.as_ref().unwrap().what, What::Setup(1)));
}

/// Operations dragged to other places, and a tool out of the library.
#[test] fn cam_operations_dragged() {
    use crate::cam;
    use mendy_document::cam::{OpKind, SetupKind, Stuff};
    let mut r = Rig::new();
    r.block();
    r.cad().home = false;
    r.cad().cm_tab = crate::state::CmTab::Cam;
    cam::new_setup(r.cad(), SetupKind::Mill);
    cam::accept(r.cad());
    for k in [OpKind::Face, OpKind::Rough, OpKind::Contour] {
        cam::new_op(r.cad(), k);
        cam::accept(r.cad());
    }
    cam::new_opposite(r.cad(), 0);
    cam::accept(r.cad());
    let names = |r: &mut Rig| -> Vec<Vec<String>> { r.cad().doc.cam.as_ref().unwrap().setups.iter().map(|s| s.ops.iter().map(|o| o.name.clone()).collect()).collect() };
    let was = names(&mut r);
    // Down, back up, and nowhere: before itself or the next.
    cam::move_op(r.cad(), (0, 0), (0, 3));
    assert_eq!(names(&mut r)[0], [1, 2, 0].map(|i: usize| was[0][i].clone()));
    cam::move_op(r.cad(), (0, 2), (0, 0));
    assert_eq!(names(&mut r), was);
    cam::move_op(r.cad(), (0, 1), (0, 2));
    assert_eq!(names(&mut r), was);
    // To the other setup, and back in one step of Undo.
    cam::move_op(r.cad(), (0, 0), (1, 0));
    assert_eq!(names(&mut r), [vec![was[0][1].clone(), was[0][2].clone()], vec![was[0][0].clone()]]);
    r.cad().undo();
    assert_eq!(names(&mut r), was);
    // In a rotary axis: the round setup, and what is not done there.
    cam::new_round(r.cad());
    let e = r.cad().cam.edit.as_ref().unwrap();
    let i = e.cam.setups.len() - 1;
    assert!(e.cam.setups[i].round && e.cam.machine.rotary.round());
    let c = r.cad().cam.edit.as_ref().unwrap().cam.clone();
    let (f, b) = cam::frame_of(r.cad(), &c, i);
    assert!(f.roll.is_some() && b.hi.x > b.lo.x);
    cam::accept(r.cad());
    cam::new_op(r.cad(), OpKind::HelixBore);
    r.cad().cam.edit = None;
    cam::move_op(r.cad(), (0, 1), (i, 0));
    assert_eq!(names(&mut r)[i].len(), 1);
    // A tool from the library is there once.
    r.cad().cam.shelf.ready();
    let e = r.cad().cam.shelf.list.iter().find(|e| e.tool.name.contains("Tap")).unwrap().clone();
    assert_eq!(e.stuff, Stuff::Aluminum);
    let mut c = r.cad().doc.cam.as_deref().unwrap().clone();
    assert_eq!(cam::shelf::take(&mut c, &e), cam::shelf::take(&mut c, &e));
}

fn cut_paths(r: &mut Rig, setup: usize) {
    use crate::cam;
    let ctx = bevy_egui::egui::Context::default();
    cam::ask(r.cad(), setup);
    let (begin, mut n, mut was) = (std::time::Instant::now(), 0, String::new());
    while r.cad().cam.busy() && begin.elapsed().as_secs() < 300 {
        if let Some((what, _)) = r.cad().cam.progress() && what != was {
            println!("    {:.1} s {what}", begin.elapsed().as_secs_f64());
            was = what;
        }
        r.0.run_system_once(commands::rebuild_system).unwrap();
        r.0.run_system_once(cam::system).unwrap();
        cam::frame(&ctx, r.cad());
        std::thread::sleep(std::time::Duration::from_millis(1));
        n += 1;
    }
    assert!(n > 0 && !r.cad().cam.busy(), "it takes too long: {was} {:?}", (r.cad().lent, r.cad().needs_rebuild));
}

/// The CAM of a part as the user makes it: a setup, operations with clicked
/// faces, toolpaths, the simulation, and the program that says what it is.
#[test] fn cam_from_clicks_to_the_program() {
    use crate::cam::{self, What};
    use mendy_document::cam::{OpKind, SetupKind};
    let ctx = bevy_egui::egui::Context::default();
    let mut r = Rig::new();
    r.block();
    r.cad().home = false;
    r.cad().cm_tab = crate::state::CmTab::Cam;
    cam::new_op(r.cad(), OpKind::Pocket);
    assert!(r.cad().cam.edit.is_none() && r.cad().doc.cam.is_none(), "there is no setup yet");
    cam::new_setup(r.cad(), SetupKind::Mill);
    assert!(r.cad().doc.cam.is_none(), "not before OK");
    // Lying flat: 10 mm along Z is the thinnest.
    let up = r.cad().cam.edit.as_ref().unwrap().cam.setups[0].up;
    assert_eq!(up.toward, mendy_document::simulation::Toward::Z);
    // A click on a side turns it, and once more back.
    let side = r.cad().out.faces.iter().position(|f| f.normal.x > 0.9).unwrap();
    for n in [1, 0] {
        r.cad().selection = vec![Sel::Face(side)];
        cam::frame(&ctx, r.cad());
        assert_eq!(cam::lit(r.cad()).0.len(), n);
    }
    cam::accept(r.cad());
    assert_eq!(r.cad().doc.cam.as_ref().unwrap().setups.len(), 1);
    // With the face selected first.
    let top = r.cad().out.faces.iter().position(|f| f.normal.z > 0.9).unwrap();
    r.cad().selection = vec![Sel::Face(top)];
    cam::new_op(r.cad(), OpKind::Face);
    assert_eq!(cam::lit(r.cad()).0, vec![top]);
    cam::accept(r.cad());
    cam::new_op(r.cad(), OpKind::Contour);
    cam::accept(r.cad());
    assert!(cam::programs(r.cad()).is_err(), "nothing is made yet");
    cut_paths(&mut r, 0);
    assert_eq!(r.cad().cam.error, None);
    let d = r.cad().cam.result().unwrap().clone();
    println!("{:?} {:?} {}", d.failed, d.trial.problems, cam::clock(d.minutes()));
    assert!(!d.bad() && d.paths.len() == 2 && cam::fresh(r.cad(), &d));
    assert!(d.off().0 < 0.05 && d.off().1 < 0.02, "{:?}", d.off());
    assert!(cam::lines(r.cad()).len() > 2);
    let p = cam::programs(r.cad()).unwrap();
    assert!(p.iter().all(|p| p.text.to_uppercase().contains("EXPERIMENTAL")), "{}", &p[0].text[..300]);
    // The stock, from the whole block to the part.
    let volume = |r: &mut Rig| -> f64 {
        cam::stock_now(r.cad());
        cam::whole(r.cad()).iter().map(|m| {
            let p = m.attribute(bevy::prelude::Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap().to_vec();
            let at = |i: usize| bevy::math::Vec3::from(p[i]).as_dvec3();
            let ids: Vec<usize> = match m.indices() { Some(i) => i.iter().collect(), None => (0..p.len()).collect() };
            ids.chunks(3).map(|t| at(t[0]).dot(at(t[1]).cross(at(t[2]))) / 6.0).sum::<f64>()
        }).sum()
    };
    r.cad().cam.stock = true;
    r.cad().cam.at = 0;
    let whole = volume(&mut r);
    assert!((whole / (44.0 * 24.0 * 11.0) - 1.0).abs() < 0.02, "{whole}");
    let mut last = whole;
    for k in [1, 2, 4] {
        r.cad().cam.at = d.trial.bits.len() * k / 4;
        let v = volume(&mut r);
        assert!(v < last + 1.0, "{v} after {last}");
        last = v;
    }
    assert!((7950.0..whole * 0.95).contains(&last), "{last}");
    // Going back is the same as never having been further.
    r.cad().cam.at = d.trial.bits.len() / 4;
    let a = volume(&mut r);
    r.cad().cam.at = 0;
    volume(&mut r);
    r.cad().cam.at = d.trial.bits.len() / 4;
    assert!((volume(&mut r) - a).abs() < 1e-3);
    // Along a piece, not from end to end, and back again.
    let k = (0..d.trial.bits.len()).filter(|i| d.trial.bits[*i].why == mendy_cam::path::For::Cut).max_by(|a, b| { let l = |i: usize| d.trial.bits[i].from.distance(d.trial.bits[i].to); l(*a).total_cmp(&l(*b)) }).unwrap();
    let mut some = |r: &mut Rig, at: usize, part: f64| { (r.cad().cam.at, r.cad().cam.part) = (at, part); volume(r) };
    let v = [(k, 0.0), (k, 0.5), (k + 1, 0.0), (k, 0.5), (k, 0.0)].map(|(at, part)| some(&mut r, at, part));
    assert!(v[0] >= v[1] && v[1] >= v[2] && (v[3] - v[1]).abs() < 1e-3 && (v[4] - v[0]).abs() < 1e-3, "{v:?}");
    r.cad().cam.part = 0.0;
    // As it runs, little is made again for each picture, and no piece of what
    // changed is left out.
    (r.cad().cam.at, r.cad().cam.play, r.cad().cam.speed) = (0, true, 20.0);
    cam::stock_now(r.cad());
    let mut was = vec![];
    cam::redone(r.cad(), &mut was);
    let (mut some, mut all, begin) = (0, 0, std::time::Instant::now());
    for _ in 0..200 {
        cam::frame(&ctx, r.cad());
        let (a, b) = cam::redone(r.cad(), &mut was);
        (some, all) = (some + a, all + b);
    }
    let each = begin.elapsed().as_secs_f64() * 1000.0 / 200.0;
    let begin = std::time::Instant::now();
    let full = cam::whole(r.cad()).len();
    println!("a picture of the simulation: {each:.2} ms, {some} of {all} tiles; all {full} of them {:.1} ms", begin.elapsed().as_secs_f64() * 1000.0);
    let d2 = r.cad().cam.result().unwrap().clone();
    let begin = std::time::Instant::now();
    let skin = d2.trial.left.skin(Some(&d2.over(&d2.trial.left)));
    println!("as it was before: {} corners, {:.1} ms and to be sent", skin.tris.len() * 3, begin.elapsed().as_secs_f64() * 1000.0);
    assert!(some * 4 < all, "{some} of {all}");
    // Played to its end.
    (r.cad().cam.at, r.cad().cam.play, r.cad().cam.speed) = (0, true, 1e6);
    cam::frame(&ctx, r.cad());
    assert!(r.cad().cam.at > 0);
    r.cad().cam.hide();
    // Kept with the part.
    let back = Document::from_json(&r.cad().doc.to_json()).unwrap();
    assert_eq!(back.cam, r.cad().doc.cam);
    // Another name changes nothing, another depth does.
    cam::change(r.cad(), |c| c.setups[0].name = "First".into());
    assert!(cam::fresh(r.cad(), &d));
    cam::edit(r.cad(), What::Op(0, 1));
    r.cad().cam.edit.as_mut().unwrap().cam.setups[0].ops[1].step_down = 1.0;
    cam::accept(r.cad());
    assert!(!cam::fresh(r.cad(), &d) && cam::programs(r.cad()).unwrap_err().contains("again"));
    r.cad().undo();
    r.step();
    assert_eq!(r.cad().doc.cam.as_ref().unwrap().setups[0].ops[1].step_down, d.cam.setups[0].ops[1].step_down);
    // A tool that is too short is told, and no program written.
    cut_paths(&mut r, 0);
    assert!(cam::programs(r.cad()).is_ok());
    cam::change(r.cad(), |c| { let n = c.setups[0].ops[1].tool; let t = c.tools.iter_mut().find(|t| t.number == n).unwrap(); (t.flute, t.length) = (4.0, 5.0); });
    cut_paths(&mut r, 0);
    let e = cam::programs(r.cad()).unwrap_err();
    println!("{e}");
    // Cancel leaves nothing behind.
    let before = r.cad().doc.cam.clone();
    cam::new_op(r.cad(), OpKind::Drill);
    r.cad().cam.edit = None;
    assert_eq!(r.cad().doc.cam, before);
}

/// Real parts, their files in MENDY_CAM_PARTS separated by colons: the usual
/// operations are made of each, and none cuts into it.
#[test] #[ignore] fn cam_of_real_parts() {
    use crate::cam;
    let list = std::env::var("MENDY_CAM_PARTS").unwrap_or_default();
    let mut wrong = vec![];
    for f in list.split(':').filter(|f| !f.is_empty()) {
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(doc) = Document::from_json(&std::fs::read_to_string(f).unwrap()) else { println!("{name}: not read"); continue };
        let mut r = Rig::new();
        r.cad().doc = doc;
        r.cad().needs_rebuild = true;
        r.cad().home = false;
        let begin = std::time::Instant::now();
        r.step();
        while (r.cad().lent || r.cad().needs_rebuild) && begin.elapsed().as_secs() < 120 { r.step(); }
        println!("{name}: built in {:.1} s, {} faces, {:?}", begin.elapsed().as_secs_f64(), r.cad().out.faces.len(), (r.cad().lent, r.cad().needs_rebuild, &r.cad().out.errors));
        r.cad().doc.cam = None;
        cam::plan_usual(r.cad());
        let begin = std::time::Instant::now();
        cut_paths(&mut r, 0);
        let took = begin.elapsed().as_secs_f64();
        if let Some(e) = r.cad().cam.error.clone() {
            println!("{name}: {e}");
            wrong.push(name);
            continue;
        }
        let d = r.cad().cam.result().unwrap().clone();
        println!("{name}: {took:.1} s, {} toolpaths, {}, left and cut in {:.3?}", d.paths.len(), cam::clock(d.minutes()), d.off());
        for (i, p) in d.paths.iter().enumerate() { println!("    ok {} [{}]: {} {}", p.name, d.cam.tool(p.tool).unwrap().name, cam::clock(d.trial.minutes[i]), p.notes.join(" ")); }
        for (i, e) in &d.failed { println!("    {}: {e}", d.cam.setups[0].ops[*i].name); }
        for p in &d.trial.problems { println!("    {}{}: {} at {:.1}", if p.bad { "BAD " } else { "" }, d.paths[p.path].name, p.text, p.at); }
        if d.bad() { wrong.push(name); }
    }
    println!("to be mended: {wrong:?}");
}

/// A center rectangle with diagonals, with lines between the middles of the
/// sides, or with none: its center stays in the middle in each case.
#[test]
fn center_rectangle_construction_lines() {
    use mendy_document::shapes::CenterLines;
    for (how, extra) in [(CenterLines::Corners, 2), (CenterLines::Midpoints, 2), (CenterLines::None, 0)] {
        let mut r = Rig::new();
        crate::prefs::set_center_lines(how);
        // The block is made 40 x 20 about the origin, fully defined.
        r.block();
        let FeatureKind::Sketch { sketch, .. } = &r.cad().doc.features[0].kind else { panic!() };
        let lines: Vec<bool> = sketch.live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. })).map(|(_, e)| e.construction).collect();
        assert_eq!((lines.iter().filter(|c| !**c).count(), lines.iter().filter(|c| **c).count()), (4, extra), "{how:?}");
        assert!(sketch.points.iter().any(|p| p.pos.distance(DVec2::new(20.0, 10.0)) < 1e-6) && sketch.points.iter().any(|p| p.pos.distance(DVec2::new(-20.0, -10.0)) < 1e-6), "{how:?}: centered");
        // About a point of its own, too.
        let mut r = Rig::new();
        r.front_sketch();
        r.tool(SketchTool::CenterRect);
        r.click(30., 10., 0.);
        r.click(42., 17., 0.);
        let sk = r.cad().active_sketch().unwrap();
        assert!(sk.live_entities().any(|(_, e)| matches!(e.kind, EntityKind::Point { .. })), "{how:?}: its center is there");
        assert_eq!(sk.live_entities().filter(|(_, e)| matches!(e.kind, EntityKind::Line { .. })).count(), 4 + extra);
        crate::prefs::set_center_lines(CenterLines::Corners);
    }
}

/// Random Colors: each part its own, copies alike, one Undo for all.
#[test]
fn random_colors_in_an_assembly() {
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.insert_block();
    r.insert_block();
    // Parts of their own beside the block that is there twice.
    for i in 0..6 {
        let asm = r.cad().asm.as_mut().unwrap();
        let mut doc = (*asm.a.parts[0].doc).clone();
        doc.name = format!("Other{i}");
        let p = asm.a.add_part(doc, None);
        let mut c = asm.a.comps[0].clone();
        (c.id, c.part) = (900 + i, p);
        asm.a.comps.push(c);
    }
    r.cad().needs_rebuild = true;
    r.frame();
    r.frame();
    let colors = |r: &mut Rig| r.cad().asm.as_ref().unwrap().a.parts.iter().map(|p| p.doc.color).collect::<Vec<_>>();
    let before = colors(&mut r);
    crate::assembly::random_colors(r.cad(), 12.34);
    r.frame();
    r.frame();
    let one = colors(&mut r);
    let far = |a: &[f32; 3], b: &[f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) > 0.05;
    for i in 0..one.len() {
        assert!(one[i].iter().all(|v| (0.0..=1.0).contains(v)));
        for j in 0..i {
            assert!(far(&one[i], &one[j]), "{i} {j}: {one:?}");
        }
    }
    // What is shown has them.
    let shown: std::collections::HashSet<[u32; 4]> = r.cad().tint.iter().map(|c| c.map(f32::to_bits)).collect();
    assert_eq!(shown.len(), one.len());
    crate::assembly::random_colors(r.cad(), 56.78);
    r.frame();
    assert_ne!(colors(&mut r), one, "other colors the next time");
    r.cad().undo();
    r.frame();
    assert_eq!(colors(&mut r), one);
    r.cad().undo();
    r.frame();
    assert_eq!(colors(&mut r), before);
    // Only the part of the component picked.
    r.cad().selection = vec![Sel::Comp(902)];
    crate::assembly::random_colors(r.cad(), 1.0);
    let now = colors(&mut r);
    assert_eq!(now.iter().zip(&before).filter(|(a, b)| a != b).count(), 1);
}

/// Random Colors changes the color alone: what the user chose stays.
#[test]
fn random_colors_keep_the_appearance() {
    use mendy_document::looks;
    let mut r = Rig::new();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.insert_block();
    let mut oak = looks::find("oak").unwrap();
    (oak.roughness, oak.metallic, oak.transparency, oak.glow) = (0.83, 0.21, 0.34, 0.12);
    let t = oak.texture.as_mut().unwrap();
    (t.size, t.angle) = (33.0, 15.0);
    let asm = r.cad().asm.as_mut().unwrap();
    let mut doc = (*asm.a.parts[0].doc).clone();
    (doc.color, doc.look, doc.material) = (oak.color, Some(oak.clone()), Some("Oak".into()));
    asm.a.parts[0].doc = std::sync::Arc::new(doc);
    r.cad().needs_rebuild = true;
    r.frame();
    r.frame();
    for seed in [12.34, 56.78] {
        crate::assembly::random_colors(r.cad(), seed);
        r.frame();
        r.frame();
        let doc = r.cad().asm.as_ref().unwrap().a.parts[0].doc.clone();
        assert_ne!(doc.color, oak.color);
        let want = looks::Appearance { color: doc.color, ..oak.clone() };
        assert_eq!(doc.look.as_ref(), Some(&want));
        assert_eq!(doc.material.as_deref(), Some("Oak"));
        crate::looks::resolve(r.cad());
        assert_eq!(r.cad().looks.of(0), Some(&want), "and so it is shown");
    }
}

/// An appearance begins as shiny as the options say, not at a fixed value.
#[test]
fn appearance_begins_with_the_shininess_chosen() {
    let mut r = Rig::new();
    crate::prefs::TEST_SHINE.with(|s| s.set(0.1));
    crate::looks_ui::start_look(r.cad(), crate::looks_ui::Level::Part);
    crate::looks_ui::apply(r.cad());
    crate::looks_ui::finish(r.cad());
    let rough = r.cad().doc.look.as_ref().unwrap().roughness;
    assert!((rough - 0.9).abs() < 1e-6, "{rough}");
    // From then on it is the part's own.
    crate::prefs::TEST_SHINE.with(|s| s.set(0.7));
    crate::looks_ui::start_look(r.cad(), crate::looks_ui::Level::Part);
    crate::looks_ui::apply(r.cad());
    crate::looks_ui::finish(r.cad());
    assert_eq!(r.cad().doc.look.as_ref().unwrap().roughness, rough);
}

/// Two fields of one name in two groups (Direction 1 and 2 of a pattern):
/// the arrows of each change that one, and only that one.
#[test]
fn arrows_of_fields_of_one_name() {
    use bevy_egui::egui;
    let ctx = egui::Context::default();
    let mut v = [10.0f64, 20.0];
    let mut rects = [egui::Rect::NOTHING; 2];
    let mut frame = |v: &mut [f64; 2], events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0., 0.), egui::vec2(300., 600.))), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            ui.set_width(280.0);
            let mut field = |ui: &mut egui::Ui, i: usize| {
                let top = ui.cursor().top();
                crate::ui::mm_field(ui, "Spacing", &mut v[i], 0.001);
                rects[i] = egui::Rect::from_min_max(egui::pos2(ui.max_rect().left(), top), egui::pos2(ui.max_rect().right(), top + 22.0));
            };
            crate::ui::group_opt(ui, "Direction 1", |ui| field(ui, 0));
            let mut on = true;
            crate::ui::group_check(ui, "Direction 2", &mut on, |ui| field(ui, 1));
        });
        out.textures_delta.clear();
        rects
    };
    frame(&mut v, vec![]);
    let at = frame(&mut v, vec![]);
    for (i, up, want) in [(0, true, [11.0, 20.0]), (1, true, [11.0, 21.0]), (1, false, [11.0, 20.0]), (0, false, [10.0, 20.0])] {
        let q = egui::pos2(at[i].right() - 8.0, at[i].center().y + if up { -5.0 } else { 5.0 });
        let press = |pressed| egui::Event::PointerButton { pos: q, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut v, vec![egui::Event::PointerMoved(q)]);
        frame(&mut v, vec![press(true)]);
        frame(&mut v, vec![press(false)]);
        frame(&mut v, vec![]);
        assert_eq!(v, want, "field {i}, {}", if up { "up" } else { "down" });
    }
}

/// What an AI needs in big assemblies: many copies at once, component
/// patterns, a color for each component, and a close look.
#[test]
fn many_components_through_the_tools() {
    use serde_json::json;
    let mut r = Rig::new();
    let dir = std::env::temp_dir().join(format!("mendy-many-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Block.mcpart");
    std::fs::write(&file, block_part().to_json()).unwrap();
    crate::assembly::new_assembly(r.cad());
    r.cad().home = false;
    r.frame();
    let call = |r: &mut Rig, tool: &str, args: serde_json::Value| -> Result<serde_json::Value, String> {
        let mut k = r.0.remove_non_send::<KernelRes>().unwrap();
        let v = crate::mcp::perform(r.cad(), &mut k.0, tool, &args);
        r.0.insert_non_send(k);
        let text: String = v["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join(" ");
        if v["isError"] == true { Err(text) } else { Ok(serde_json::from_str(&text).unwrap_or(v)) }
    };
    let got = call(&mut r, "insert_component", json!({ "path": file, "positions": [[0, 0, 0], [0, 0, 100], { "position": [0, 0, 200], "rotation_deg": [0, 90, 0] }] })).unwrap();
    assert_eq!((got["created"].as_array().unwrap().len(), &got["components_in_all"]), (3, &json!(3)));
    assert_eq!(got["created"][2], "Block<3>");
    assert!(call(&mut r, "insert_component", json!({ "path": file, "positions": [[0, 0]] })).is_err());
    // A row of ten of the first, and one Undo takes them away.
    let got = call(&mut r, "component_pattern", json!({ "components": ["Block<1>"], "kind": "linear", "direction": "x", "spacing": 80, "count": 10 })).unwrap();
    assert_eq!((got["created"].as_array().unwrap().len(), &got["components_in_all"]), (9, &json!(12)), "{got}");
    let name = got["pattern"].as_str().unwrap().to_string();
    let comps = |r: &mut Rig| r.cad().asm.as_ref().unwrap().a.comps.clone();
    let xs: Vec<f64> = comps(&mut r)[3..].iter().map(|c| c.pose.t.x).collect();
    assert!(xs.iter().enumerate().all(|(i, x)| (x - 80.0 * (i + 1) as f64).abs() < 1e-6), "{xs:?}");
    r.cad().undo();
    r.frame();
    assert_eq!(comps(&mut r).len(), 3);
    r.cad().redo();
    r.frame();
    // A color of its own, which the copies take; another stays as its part.
    call(&mut r, "set_appearance", json!({ "components": ["Block<1>"], "color": [1.0, 0.0, 0.0] })).unwrap();
    r.frame();
    crate::looks::resolve(r.cad());
    let n = r.cad().out.faces.len() / 12;
    let color = |r: &mut Rig, comp: usize| r.cad().looks.of(comp * n).map(|a| a.color);
    assert_eq!((color(&mut r, 0), color(&mut r, 1), color(&mut r, 5)), (Some([1.0, 0.0, 0.0]), None, Some([1.0, 0.0, 0.0])));
    let kept = mendy_document::assembly::Assembly::from_json(&r.cad().asm.as_ref().unwrap().a.to_json()).unwrap();
    assert_eq!(kept.comps, comps(&mut r), "and it is in the file");
    // Glass: what is behind it is seen.
    call(&mut r, "set_appearance", json!({ "components": ["Block<2>"], "appearance": "clear glass" })).unwrap();
    crate::looks::resolve(r.cad());
    let shot = |r: &mut Rig, a: serde_json::Value| {
        let v = call(r, "render_view", a).unwrap();
        v["content"][0]["data"].as_str().unwrap().to_string()
    };
    let all = shot(&mut r, json!({ "view": "front", "width": 200, "height": 150 }));
    let near = shot(&mut r, json!({ "view": "front", "width": 200, "height": 150, "components": ["Block<2>"] }));
    let alone = shot(&mut r, json!({ "view": "front", "width": 200, "height": 150, "components": ["Block<2>"], "alone": true }));
    let side = shot(&mut r, json!({ "from": [1, 1, 0], "width": 200, "height": 150, "box": [[0, 0, 0], [10, 10, 10]] }));
    assert!(all != near && near != alone && near != side);
    assert!(call(&mut r, "render_view", json!({ "components": ["Nothing<1>"] })).is_err());
    call(&mut r, "set_appearance", json!({ "components": ["Block<1>"], "appearance": "none" })).unwrap();
    assert!(comps(&mut r)[0].look.is_none());
    // Round an axis, and away with the row by its name.
    let got = call(&mut r, "component_pattern", json!({ "components": ["Block<2>"], "kind": "circular", "axis": "y", "count": 4 })).unwrap();
    assert_eq!(got["created"].as_array().unwrap().len(), 3);
    let last = comps(&mut r).last().unwrap().pose.t;
    assert!(last.distance(bevy::math::DVec3::new(-100.0, 0.0, 0.0)) < 1e-6 || last.distance(bevy::math::DVec3::new(100.0, 0.0, 0.0)) < 1e-6, "{last}");
    call(&mut r, "delete_component", json!({ "name": name })).unwrap();
    assert_eq!(comps(&mut r).len(), 6);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Move Entities, From/To (#71): all of a sketch by one of its points onto
/// the origin, with its sizes; and Copy the same way.
#[test]
fn entities_are_moved_from_a_point_onto_the_origin() {
    let mut r = Rig::new();
    r.front_sketch();
    let (l, m) = {
        let s = r.cad().active_sketch_mut().unwrap();
        let p = [(12.0, 7.0), (22.0, 7.0), (22.0, 13.0), (12.0, 13.0)].map(|(x, y)| s.add_point(DVec2::new(x, y)));
        let l: Vec<usize> = (0..4).map(|i| s.add_line(p[i], p[(i + 1) % 4], false)).collect();
        s.add_constraint(Constraint::Distance { a: p[0], b: p[1], value: 10.0, orient: mendy_document::sketch::DistOrient::Horizontal }, DVec2::ZERO);
        s.solve();
        (l, p)
    };
    commands::select_entities(r.cad());
    assert_eq!(r.cad().selection.len(), 4);
    sketch_mode::start_xform(r.cad(), Xform::Move);
    let w = draw(r.cad(), crate::ui::sketch_pm);
    assert!(w.contains("From/To") && w.contains("X/Y") && w.contains("Start point"), "{w}");
    // Not quite on the corner, nor on the origin: both snap.
    r.click(12.2, 7.2, 0.0);
    assert!(r.cad().xform.base.is_some_and(|b| b.distance(DVec2::new(12.0, 7.0)) < 1e-9), "{:?}", r.cad().xform.base);
    // Escape goes back to the start point.
    r.key(KeyCode::Escape);
    assert!(r.cad().xform.base.is_none() && r.cad().xform.placing(SketchTool::Xform(Xform::Move)));
    r.click(12.2, 7.2, 0.0);
    r.click(0.2, -0.2, 0.0);
    assert_eq!(r.cad().sketch.as_ref().unwrap().tool, SketchTool::Select);
    let at = |r: &mut Rig| m.map(|p| r.sk().p(p));
    for (p, want) in at(&mut r).into_iter().zip([(0.0, 0.0), (10.0, 0.0), (10.0, 6.0), (0.0, 6.0)]) {
        assert!(p.distance(DVec2::new(want.0, want.1)) < 1e-6, "{p} {want:?}");
    }
    assert_eq!(r.sk().live_constraints().count(), 1, "its size is kept");
    // Copied: picked in the tool, then the right button for the points.
    r.cad().selection.clear();
    sketch_mode::start_xform(r.cad(), Xform::Copy);
    assert!(!r.cad().xform.placing(SketchTool::Xform(Xform::Copy)));
    r.click(5.0, 6.0, 0.0);
    sketch_mode::apply_tool(r.cad());
    r.click(10.0, 6.0, 0.0);
    r.click(30.0, 20.0, 0.0);
    let lines: Vec<(DVec2, DVec2)> = { let s = r.sk(); (0..s.entities.len()).filter(|e| !s.entities[*e].deleted && !l.contains(e)).filter_map(|e| s.line_points(e)).map(|(a, b)| (s.p(a), s.p(b))).collect() };
    assert_eq!(lines.len(), 1);
    assert!((lines[0].0.y - 20.0).abs() < 1e-6 && (lines[0].0.x - 30.0).abs() < 1e-6, "{lines:?}");
}

/// What is drawn from the origin can be moved off it, with its size.
#[test]
fn entities_on_the_origin_are_moved() {
    use mendy_document::sketch::{DistOrient, ORIGIN};
    let mut s = Sketch::new();
    let b = s.add_point(DVec2::new(10.0, 0.0));
    let c = s.add_point(DVec2::new(0.0, 5.0));
    let (l, k) = (s.add_line(ORIGIN, b, false), s.add_line(ORIGIN, c, false));
    s.add_constraint(Constraint::Distance { a: ORIGIN, b, value: 10.0, orient: DistOrient::Horizontal }, DVec2::ZERO);
    let t = mendy_document::sketch_ops::Placement { center: DVec2::ZERO, angle: 0.0, scale: 1.0, shift: DVec2::new(3.0, 4.0) };
    mendy_document::sketch_ops::transform(&mut s, &[l, k], &t).unwrap();
    let (a, b) = s.line_points(l).unwrap();
    assert!(s.p(a).distance(DVec2::new(3.0, 4.0)) < 1e-9 && s.p(b).distance(DVec2::new(13.0, 4.0)) < 1e-9);
    assert_eq!(s.line_points(k).unwrap().0, a, "their shared end stays shared");
    assert_eq!(s.live_constraints().count(), 1);
    assert_eq!(s.p(ORIGIN), DVec2::ZERO);
}

/// Two things measured where there is no plain distance between them (#72).
#[test]
fn an_edge_and_a_face_are_measured() {
    let mut r = Rig::new();
    r.block();
    let out = r.cad().out.clone();
    let top = out.faces.iter().position(|f| f.planar && f.normal.z > 0.9).unwrap();
    let under = out.edges.iter().position(|e| e.fine.iter().all(|p| (p.z - out.bbox.unwrap().0.z).abs() < 1e-6)).unwrap();
    r.cad().selection = vec![Sel::Edge(under), Sel::Face(top)];
    assert_eq!(crate::evaluate::short(r.cad()).unwrap(), "Normal Distance: 10 mm");
    // Square to it: how near it comes.
    let up = out.edges.iter().position(|e| { let r = e.edge_ref(); (r.b - r.a).normalize().z.abs() > 0.9 }).unwrap();
    r.cad().selection = vec![Sel::Face(top), Sel::Edge(up)];
    assert_eq!(crate::evaluate::short(r.cad()).unwrap(), "Minimum Distance: about 0 mm");
}

/// Miter Flange as it is made by hand: an edge clicked starts its profile on
/// a plane square to it; after the sketch the edge is chosen already.
#[test]
fn a_miter_flange_begins_at_an_edge() {
    use mendy_document::extra::{Extra, ExtraKind};
    let mut r = Rig::new();
    let mut s = Sketch::new();
    let p: Vec<_> = [(0., 0.), (60., 0.), (60., 40.), (0., 40.)].iter().map(|(x, y)| s.add_point(DVec2::new(*x, *y))).collect();
    (0..4).for_each(|i| _ = s.add_line(p[i], p[(i + 1) % 4], false));
    let s = r.cad().doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
    r.cad().doc.add_feature(FeatureKind::Extra(Extra::SheetBase { sketch: s, thickness: 2., radius: 2., k: 0.5, depth: 10., mid_plane: false, reverse: false, allow: Default::default() }));
    r.cad().needs_rebuild = true;
    r.step();
    let (count, volume) = (r.cad().doc.features.len(), r.cad().out.volume);
    let edge = |r: &mut Rig, x: f64, y: f64| r.cad().out.edges.iter().position(|e| e.edge_ref().mid.distance(DVec3::new(x, y, 2.)) < 1e-6).unwrap();
    let start = |r: &mut Rig| {
        commands::start_command(r.cad(), CadCmd::Extra(ExtraKind::MiterFlange));
        let e = edge(r, 30., 0.);
        r.cad().pick_point = Some(DVec3::new(50., 0., 2.));
        assert!(commands::pm_pick(r.cad(), Sel::Edge(e)));
        r.step();
        let f = r.cad().sketch.as_ref().expect("a sketch").frame;
        assert!(f.normal().x.abs() > 1. - 1e-9 && f.origin.distance(DVec3::new(60., 0., 2.)) < 1e-6, "{f:?}");
        f
    };
    // Left without drawing anything: no sketch and no plane stays.
    start(&mut r);
    commands::exit_sketch(r.cad(), true);
    r.step();
    assert!(r.cad().doc.features.len() == count && r.cad().pm.is_none());
    let f = start(&mut r);
    let at = [(0., 2.), (0., 17.), (-8., 17.)].map(|(y, z)| f.to_local(DVec3::new(60., y, z)));
    let k = r.cad().active_sketch_mut().unwrap();
    let p = at.map(|q| k.add_point(q));
    k.add_line(p[0], p[1], false);
    k.add_line(p[1], p[2], false);
    commands::exit_sketch(r.cad(), true);
    r.step();
    let chosen = |r: &mut Rig| match &r.cad().pm.as_ref().unwrap().draft {
        FeatureKind::Extra(Extra::MiterFlange { edges, sketch, .. }) => { assert!(*sketch != crate::commands::NO_SKETCH); edges.len() }
        k => panic!("{k:?}"),
    };
    assert_eq!(chosen(&mut r), 1);
    for (x, y) in [(60., 20.), (30., 40.), (0., 20.)] {
        let e = edge(&mut r, x, y);
        assert!(commands::pm_pick(r.cad(), Sel::Edge(e)));
    }
    assert_eq!(chosen(&mut r), 4);
    commands::ok_pm(r.cad());
    r.step();
    assert!(r.cad().out.errors.is_empty() && r.cad().pm.is_none(), "{:?}", r.cad().out.errors);
    assert!(r.cad().out.volume > volume + 2. * 200. * 15.);
    assert_eq!(r.cad().doc.features.len(), count + 3);
}
