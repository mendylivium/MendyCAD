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
        w.insert_resource(ViewInfo { target: Vec3::ZERO, rot: Quat::IDENTITY, scale: 0.1, eye: None, viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true });
        w.insert_non_send(KernelRes(mendy_kernel::Kernel::new()));
        Rig(w)
    }
    fn cad(&mut self) -> &mut Cad { self.0.resource_mut::<Cad>().into_inner() }
    fn look(&mut self, rot: Quat) { self.0.resource_mut::<ViewInfo>().rot = rot; }
    fn step(&mut self) {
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
    r.click(5., 3., 10.);
    assert!(r.cad().sketch.is_some());
    r.click(8., 4., 10.);
    commands::exit_sketch(r.cad(), true);
    r.step();
    r.vol(8000. - PI * 3.3 * 3.3 * 10.);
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
    let vi = ViewInfo { target: Vec3::new(1., 2., 3.), rot: Quat::from_rotation_y(0.4), scale: 0.1, eye: Some(250.), viewport: Rect::new(0., 0., 1000., 800.), cursor: None, over_viewport: true };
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
    let source = dir.join("Block.mendy");
    std::fs::write(&source, doc.to_json()).unwrap();
    let load = |r: &mut Rig, name: &str| {
        let path = dir.join(name);
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        commands::part_opened(r.cad(), crate::platform::Opened { pick: crate::platform::Pick::Part, name: name.into(), path: Some(path), text, bytes: None });
        r.frame();
    };
    let mut r = Rig::new();
    load(&mut r, "Block.mendy");
    assert_eq!(r.cad().out.bodies.len(), 2);
    crate::bodies::start(r.cad(), None);
    let d = r.cad().save_bodies.take().unwrap();
    crate::bodies::save(r.cad(), &d).unwrap();
    r.frame();
    // The assembly is in front, with both bodies where they were.
    assert!(r.cad().in_assembly());
    assert_eq!(r.cad().out.bodies.len(), 2);
    let (vol, fixed) = (r.cad().out.volume, r.cad().asm.as_ref().unwrap().a.comps.iter().all(|c| c.fixed));
    assert!((vol - 1500.0).abs() < 1e-6 && fixed, "{vol}");
    // Again, it would overwrite the assembly.
    load(&mut r, "Block.mendy");
    assert!(crate::bodies::save(r.cad(), &d).is_err());
    // The source changes: so does the assembly.
    if let Some(FeatureKind::Extrude { params, .. }) = doc.get_mut(boss).map(|f| &mut f.kind) {
        params.depth = 15.0;
    }
    std::fs::write(&source, doc.to_json()).unwrap();
    load(&mut r, "Block-Assembly.mendyasm");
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
    assert_eq!(crate::scene::fmt_dim(&mendy_document::sketch::Constraint::Angle { l1: 0, l2: 1, value: 0.5 }, 28.65), "28.65°");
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
