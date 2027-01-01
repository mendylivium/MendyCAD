use super::*;
use serde_json::json;
use std::sync::mpsc::channel;

struct Rig {
    cad: Cad,
    kernel: Kernel,
    p: Pilot,
    vi: ViewInfo,
    /// Seconds the last request took, and the commands' names seen.
    took: f32,
    words: Vec<String>,
}

impl Rig {
    fn new() -> Rig {
        let mut r = Rig { cad: Cad { home: false, ..Cad::default() }, kernel: Kernel::new(), p: Pilot::default(), vi: ViewInfo { scale: 0.1, viewport: bevy::math::Rect::new(0.0, 0.0, 1000.0, 800.0), ..Default::default() }, took: 0.0, words: vec![] };
        r.p.cfg = Config { chat: true, outside: true, speed: 1, follow: true };
        r
    }

    /// A frame. Something may be checked in it.
    fn frame(&mut self) -> bool {
        // As the camera does it.
        if let Some((t, q, s)) = self.cad.ai.view.take() {
            (self.vi.target, self.vi.rot, self.vi.scale) = (t, q, s);
        }
        let on = self.p.tick(1.0 / 60.0, &mut self.cad, &mut self.kernel, &self.vi);
        if on && self.words.last() != Some(&self.p.words) {
            self.words.push(self.p.words.clone());
        }
        on
    }

    fn begin(&mut self, tool: &str, args: Value) -> std::sync::mpsc::Receiver<Value> {
        let (tx, rx) = channel();
        if let Some((reply, tool, args)) = self.p.take(&self.cad, "Claude".into(), None, tool.into(), args, tx) {
            let _ = reply.send(mcp::perform(&mut self.cad, &mut self.kernel, &tool, &args));
        }
        rx
    }

    fn run(&mut self, tool: &str, args: Value) -> Value {
        let rx = self.begin(tool, args);
        (self.took, self.words) = (0.0, vec![]);
        for _ in 0..60 * 120 {
            if let Ok(v) = rx.try_recv() {
                return v;
            }
            self.frame();
            self.took += 1.0 / 60.0;
        }
        panic!("{tool} was never answered");
    }

    #[track_caller]
    fn ok(&mut self, tool: &str, args: Value) -> Value {
        let v = self.run(tool, args);
        assert!(v.get("isError").is_none(), "{tool}: {v}");
        v
    }

    fn names(&self) -> Vec<&str> {
        self.cad.doc.features.iter().map(|f| f.name.as_str()).collect()
    }

    /// Nothing of a show is left behind.
    #[track_caller]
    fn clean_show(&self) {
        assert!(!self.cad.ai.hide && self.cad.ai.sketch.is_none() && !self.cad.ai.moving && self.cad.moving.is_none());
        assert!(self.p.show.is_none() && self.p.old.is_none());
    }

    #[track_caller]
    fn clean(&self) {
        self.clean_show();
        assert!(self.p.job.is_none());
    }
}

fn sketch() -> Value {
    json!({ "plane": "front", "entities": [{ "type": "rectangle", "corner": [0, 0], "width": 60, "height": 40 }, { "type": "circle", "center": [30, 20], "diameter": 16 }] })
}

#[test]
fn a_sketch_is_drawn_and_an_extrusion_grows() {
    let mut r = Rig::new();
    let rx = r.begin("create_sketch", sketch());
    // The lines come one after another, then the dimensions.
    let (mut pens, mut held) = (vec![], false);
    while rx.try_recv().is_err() {
        r.frame();
        if let Some(Show { what: What::Sketch { lines, dims, .. }, t, .. }) = r.p.show() {
            assert_eq!(lines.len(), 5);
            assert!(!dims.is_empty());
            held |= r.cad.ai.sketch.is_some();
            pens.push((lines.iter().filter(|l| l.1 <= *t).count(), r.p.at.unwrap()));
        }
        assert!(pens.len() < 2000);
    }
    assert!(held && pens.windows(2).all(|w| w[0].0 <= w[1].0) && pens.last().unwrap().0 == 5);
    assert!(pens.iter().any(|p| p.1.distance(pens[0].1) > 20.0), "the pointer draws");
    r.clean();
    // The view is square to the sketch.
    assert!((r.vi.rot * Vec3::Z).distance(Vec3::Z) < 1e-3);

    let rx = r.begin("extrude", json!({ "sketch": "Sketch1", "depth": 10 }));
    let mut tips = vec![];
    while rx.try_recv().is_err() {
        r.frame();
        if let Some(s @ Show { what: What::Grow(g), .. }) = r.p.show() {
            assert!(r.cad.ai.hide && r.p.old().is_some());
            let (tris, lines) = g.grown(s.eased());
            assert!(!tris.is_empty() && !lines.is_empty());
            tips.push(tris.iter().flatten().map(|p| p.z.abs()).fold(0.0, f64::max));
        }
        assert!(tips.len() < 2000);
    }
    assert!(tips.len() > 20 && tips.windows(2).all(|w| w[0] <= w[1] + 1e-9), "it grows");
    assert!((tips.last().unwrap() - 10.0).abs() < 0.05, "{:?}", tips.last());
    r.clean();
    // Seen from the side now: one cannot see it grow from above.
    assert!((r.vi.rot * Vec3::Z).dot(Vec3::Z).abs() < 0.97);
    let full = 24000.0 - std::f64::consts::PI * 64.0 * 10.0;
    assert!((r.cad.out.volume - full).abs() < 1.0);
}

/// Where the model is at each moment is what a plain extrusion to there is.
#[test]
fn what_grows_is_a_closed_solid_of_the_right_size() {
    let mut r = Rig::new();
    r.ok("create_sketch", sketch());
    let before = show::Before::of(&r.cad, true);
    mcp::perform(&mut r.cad, &mut r.kernel, "extrude", &json!({ "sketch": "Sketch1", "depth": 10, "end": "mid_plane" }));
    let shows = show::shows(&r.cad, &before);
    let What::Grow(g) = &shows[0].what else { panic!("it grows") };
    for e in [0.25, 1.0] {
        let (tris, _) = g.grown(e);
        let (lo, hi) = show::around(tris.iter().flatten().copied()).unwrap();
        assert!((hi.z - 5.0 * e).abs() < 1e-9 && (lo.z + 5.0 * e).abs() < 1e-9);
        assert!((hi.x - lo.x - 60.0).abs() < 1e-6);
    }
    assert!(matches!(shows[1].what, What::Flash(ref t) if !t.is_empty()));
}

#[test]
fn a_turned_part_grows_about_its_axis() {
    let mut r = Rig::new();
    r.ok("create_sketch", json!({ "plane": "front", "entities": [{ "type": "line", "from": [0, 0], "to": [0, 30], "construction": true }, { "type": "rectangle", "corner": [10, 0], "width": 5, "height": 30 }] }));
    for angle in [360, 90] {
        let before = show::Before::of(&r.cad, true);
        let v = mcp::perform(&mut r.cad, &mut r.kernel, "revolve", &json!({ "sketch": "Sketch1", "angle_deg": angle }));
        assert!(v.get("isError").is_none(), "{v}");
        let shows = show::shows(&r.cad, &before);
        let What::Grow(g) = &shows[0].what else { panic!("it grows") };
        let (lo, hi) = show::around(g.grown(1.0).0.iter().flatten().copied()).unwrap();
        let (a, b) = r.cad.out.bbox.unwrap();
        assert!(lo.distance(a) < 0.3 && hi.distance(b) < 0.3, "{angle}: {lo} {hi}, not {a} {b}");
        mcp::perform(&mut r.cad, &mut r.kernel, "undo", &json!({}));
    }
}

#[test]
fn a_cut_is_shown_only_as_far_as_the_body_goes() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
    for (x, grows) in [(0.0, true), (30.0, false)] {
        r.ok("create_sketch", json!({ "plane": { "face": [20, 10, 10] }, "entities": [{ "type": "circle", "center": [x, 0], "diameter": 12 }] }));
        let before = show::Before::of(&r.cad, true);
        let name = r.names().last().unwrap().to_string();
        let v = mcp::perform(&mut r.cad, &mut r.kernel, "extrude", &json!({ "sketch": name, "depth": 4, "cut": true }));
        assert!(v.get("isError").is_none(), "{v}");
        let shows = show::shows(&r.cad, &before);
        assert_eq!(matches!(shows[0].what, What::Grow(_)), grows, "{x}");
        if let What::Grow(g) = &shows[0].what {
            // What fills the cut goes down from the face.
            let z = |e: f64| g.grown(e).0.iter().flatten().map(|p| p.z).fold(f64::MAX, f64::min);
            assert!((z(0.5) - 8.0).abs() < 1e-6 && (z(1.0) - 6.0).abs() < 1e-6);
        }
    }
}

/// A hole changes the face it is in, which is still that face.
#[test]
fn only_what_is_new_lights_up() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
    let before = show::Before::of(&r.cad, false);
    mcp::perform(&mut r.cad, &mut r.kernel, "hole", &json!({ "position": [10, 5, 10], "diameter": 6 }));
    let shows = show::shows(&r.cad, &before);
    // (The sketch of the hole has only a point: not drawn.)
    let Some(What::Flash(t)) = shows.last().map(|s| &s.what) else { panic!("lit") };
    let (lo, hi) = show::around(t.iter().flatten().map(|p| p.as_dvec3())).unwrap();
    assert!(hi.x - lo.x < 6.1 && hi.y - lo.y < 6.1, "{lo} {hi}");
}

#[test]
fn the_pointer_goes_to_what_is_picked_and_not_to_everything() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
    let holes: Vec<Value> = (0..12).map(|i| json!([-25 + i * 4, 0, 10])).collect();
    let picks = plan::picks(&r.cad, "hole", &json!({ "positions": holes, "diameter": 3 }));
    assert_eq!(picks.len(), plan::MOST_PICKS);
    assert_eq!(picks[0], Place::Spot(DVec3::new(-25.0, 0.0, 10.0)));
    // An index is as good as a point, and a wrong one is no place at all.
    assert!(matches!(plan::picks(&r.cad, "fillet", &json!({ "edges": [0], "radius": 1 }))[..], [Place::Spot(_)]));
    assert!(plan::picks(&r.cad, "fillet", &json!({ "edges": [999, "x", [1, 2]], "radius": 1 })).is_empty());
    assert_eq!(plan::picks(&r.cad, "set_dimension", &json!({ "name": "D1@Sketch1", "value": 1 })), [Place::Row("Sketch1".into())]);
    r.ok("hole", json!({ "positions": holes, "diameter": 3 }));
    assert!(r.took < 8.0, "{}", r.took);
    r.clean();
}

/// The same model, whether it is acted out or not.
#[test]
fn a_batch_is_acted_out_step_by_step_and_answers_the_same() {
    let batch = json!({ "commands": [
        { "command": "create_sketch", "params": sketch() },
        { "command": "extrude", "params": { "sketch": "Sketch1", "depth": 10 } },
        { "command": "fillet", "params": { "edges": [[0, 0, 5], [60, 0, 5]], "radius": 3 } },
    ], "expect": { "volume_mm3": 21950, "tol": 200 } });
    let mut plain = Rig::new();
    let want = mcp::perform(&mut plain.cad, &mut plain.kernel, "batch", &batch);
    let mut r = Rig::new();
    let got = r.ok("batch", batch.clone());
    assert_eq!(got, want);
    assert_eq!(r.cad.doc, plain.cad.doc);
    assert!(r.words.contains(&"Sketch".into()) && r.words.contains(&"Extruded Boss/Base".into()) && r.words.contains(&"Fillet".into()), "{:?}", r.words);
    assert!(r.took > 3.0 && r.took < 20.0, "{}", r.took);
    r.clean();
    // At once when it is so set, and five times as fast at 5.
    let slow = r.took;
    for (speed, most) in [(0, 0.1), (5, slow * 0.5)] {
        let mut r = Rig::new();
        r.p.cfg.speed = speed;
        assert_eq!(r.ok("batch", batch.clone()), want);
        assert!(r.took < most, "{speed}: {}", r.took);
    }
}

#[test]
fn a_long_batch_ends_in_time() {
    let mut r = Rig::new();
    let commands: Vec<Value> = (0..60).map(|i| json!({ "command": "box", "params": { "center": [i * 20, 0, 5], "size": [10, 10, 10], "merge": false } })).collect();
    r.ok("batch", json!({ "commands": commands }));
    assert!(r.took < 60.0, "{}", r.took);
    assert_eq!(r.cad.out.bodies.len(), 60);
}

#[test]
fn a_batch_that_fails_changes_nothing() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
    let doc = r.cad.doc.clone();
    let v = r.run("batch", json!({ "commands": [
        { "command": "create_sketch", "params": { "plane": "top", "entities": [{ "type": "circle", "center": [0, 0], "diameter": 8 }] } },
        { "command": "extrude", "params": { "sketch": "No such sketch", "depth": 10 } },
    ] }));
    assert_eq!(v["isError"], true);
    assert!(v.to_string().contains("All steps were undone"), "{v}");
    assert_eq!(r.cad.doc.features, doc.features);
    r.clean();
}

#[test]
fn stop_applies_nothing() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
    let n = r.cad.doc.features.len();
    // While it is on its way.
    let rx = r.begin("fillet", json!({ "edges": [[30, 0, 10]], "radius": 2 }));
    (0..5).for_each(|_| { r.frame(); });
    r.p.stop(&mut r.cad, &mut r.kernel);
    assert_eq!(rx.try_recv().unwrap()["isError"], true);
    assert_eq!(r.cad.doc.features.len(), n);
    r.clean();
    // The next call is told to end its turn; later ones run.
    assert!(r.run("box", json!({ "size": [1, 1, 1] })).to_string().contains("stopped"));
    (0..60 * 4).for_each(|_| { r.frame(); });
    // In the middle of a batch: what it did is undone.
    let rx = r.begin("batch", json!({ "commands": [{ "command": "fillet", "params": { "edges": [[30, 0, 10]], "radius": 2 } }, { "command": "create_sketch", "params": sketch() }] }));
    while r.cad.doc.features.len() == n {
        r.frame();
    }
    r.p.stop(&mut r.cad, &mut r.kernel);
    assert!(rx.try_recv().unwrap().to_string().contains("undone"));
    assert_eq!(r.cad.doc.features.len(), n);
    r.clean();
}

#[test]
fn the_user_can_take_over_and_the_ai_is_told() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
    let rx = r.begin("batch", json!({ "commands": [{ "command": "fillet", "params": { "edges": [[30, 0, 10]], "radius": 2 } }, { "command": "extrude", "params": { "sketch": "Nowhere", "depth": 1 } }] }));
    while r.cad.doc.features.len() == 2 {
        r.frame();
    }
    r.p.pause(&mut r.cad);
    r.clean_show();
    let n = r.cad.doc.features.len();
    for _ in 0..600 {
        assert!(r.frame(), "nothing else runs");
    }
    assert_eq!(r.cad.doc.features.len(), n);
    assert!(rx.try_recv().is_err());
    // The user's own change.
    let id = r.cad.doc.features[0].id;
    r.cad.checkpoint();
    r.cad.doc.features.iter_mut().find(|f| f.id == id).unwrap().name = "Mine".into();
    r.p.resume(&r.cad);
    while r.p.job.is_some() {
        r.frame();
    }
    let v = rx.try_recv().unwrap();
    // The second step failed: what the user did is not undone with it.
    assert!(v.to_string().contains("The steps before it stay done") && v.to_string().contains("renamed Sketch1 to Mine"), "{v}");
    assert_eq!(r.names()[0], "Mine");
    r.clean();
}

#[test]
fn it_waits_for_the_user_to_finish() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
    let rx = r.begin("fillet", json!({ "edges": [[30, 0, 10]], "radius": 2 }));
    r.frame();
    crate::commands::start_command(&mut r.cad, crate::state::CadCmd::Fillet);
    assert!(r.cad.pm.is_some());
    (0..300).for_each(|_| { r.frame(); });
    assert!(rx.try_recv().is_err() && r.cad.pm.is_some());
    assert_eq!(r.p.words, "Waiting for you");
    r.cad.pm = None;
    while r.p.job.is_some() {
        r.frame();
    }
    assert!(rx.try_recv().unwrap().get("isError").is_none());
    // Paused for long: told to end its turn, and nothing done.
    let n = r.cad.doc.features.len();
    let rx = r.begin("fillet", json!({ "edges": [[30, 40, 10]], "radius": 2 }));
    r.frame();
    r.p.pause(&mut r.cad);
    for _ in 0..(PATIENCE as usize + 2) * 10 {
        r.p.tick(0.1, &mut r.cad, &mut r.kernel, &r.vi);
    }
    assert!(rx.try_recv().unwrap().to_string().contains("paused"));
    assert_eq!(r.cad.doc.features.len(), n);
}

#[test]
fn another_document_is_left_alone() {
    let mut r = Rig::new();
    let rx = r.begin("create_sketch", sketch());
    r.frame();
    r.cad.uid += 1;
    while r.p.job.is_some() {
        r.frame();
    }
    assert!(rx.try_recv().unwrap().to_string().contains("another document"));
    assert!(r.cad.doc.features.is_empty());
}

#[test]
fn the_whole_model_stays_in_sight() {
    let mut r = Rig::new();
    let all = |r: &Rig| {
        let (a, b) = r.cad.out.bbox.unwrap();
        for i in 0..8 {
            let p = r.vi.to_screen_d(DVec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }));
            assert!(r.vi.viewport.contains(p), "{p} at {}", r.vi.scale);
        }
        // And is not far away.
        assert!(a.distance(b) as f32 / r.vi.scale > 300.0);
    };
    r.ok("box", json!({ "center": [0, 0, 5], "size": [100, 60, 10] }));
    all(&r);
    r.ok("hole", json!({ "positions": [[45, 25, 10]], "diameter": 3 }));
    all(&r);
    r.ok("fillet", json!({ "edges": [[-50, 0, 10]], "radius": 2 }));
    all(&r);
    // Something very small is gone to.
    r.ok("box", json!({ "center": [3000, 0, 5], "size": [3000, 3000, 10], "merge": false }));
    r.ok("hole", json!({ "positions": [[-20, 10, 10]], "diameter": 2 }));
    assert!(3.0 / r.vi.scale > 15.0, "{}", r.vi.scale);
}

#[test]
fn turning_the_view_lets_go_of_following() {
    let mut r = Rig::new();
    r.ok("create_sketch", sketch());
    assert!(r.p.follows());
    // Between two commands, while the AI thinks.
    r.p.turned();
    let was = (r.vi.target, r.vi.rot, r.vi.scale);
    r.ok("extrude", json!({ "sketch": "Sketch1", "depth": 10 }));
    assert!(!r.p.follows());
    assert_eq!((r.vi.target, r.vi.rot, r.vi.scale), was, "the view stays");
    // A new message begins with following, and a turn in it ends that.
    r.p.chats(true);
    assert!(r.p.follows());
    r.p.turned();
    r.p.chats(true);
    assert!(!r.p.follows());
    r.p.set_follow(true);
    r.ok("fillet", json!({ "edges": [[0, 0, 5]], "radius": 2 }));
    assert_ne!((r.vi.target, r.vi.rot, r.vi.scale), was);
}

#[test]
fn what_is_off_or_only_looks_runs_at_once() {
    let mut r = Rig::new();
    r.p.cfg.outside = false;
    r.ok("box", json!({ "center": [0, 0, 5], "size": [10, 10, 10] }));
    assert!(r.took < 0.02 && r.p.job.is_none());
    r.p.cfg.outside = true;
    r.ok("get_state", json!({}));
    assert!(r.took < 0.02);
    assert_eq!(r.p.words, "Looking at the model");
    // Nobody sees the frames of a window that is out of sight.
    let rx = r.begin("create_sketch", sketch());
    let mut n = 0;
    while rx.try_recv().is_err() {
        r.p.tick(2.0, &mut r.cad, &mut r.kernel, &r.vi);
        n += 1;
        assert!(n < 15);
    }
}

#[test]
fn names_are_short() {
    for (a, b) in [("Claude Code (your Claude subscription)", "Claude"), ("claude-ai", "Claude"), ("Gemini CLI", "Gemini"), ("Other (Ollama...)", "AI"), ("", "AI"), ("goose", "goose")] {
        assert_eq!(short(a), b);
    }
    assert_eq!(speed_name(0), "Instant");
}

#[test]
fn components_come_to_their_places() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [20, 20, 10] }));
    let dir = std::env::temp_dir().join(format!("mendy_pointer_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Block.mcpart");
    let v = mcp::perform(&mut r.cad, &mut r.kernel, "save_document", &json!({ "path": path }));
    assert!(v.get("isError").is_none(), "{v}");
    mcp::perform(&mut r.cad, &mut r.kernel, "new_document", &json!({ "kind": "assembly" }));
    r.ok("insert_component", json!({ "path": path, "position": [0, 0, 0] }));
    r.ok("insert_component", json!({ "path": path, "position": [50, 0, 0] }));
    r.clean();
    let rx = r.begin("move_component", json!({ "component": "Block<2>", "position": [50, 0, 80] }));
    let mut z = vec![];
    while rx.try_recv().is_err() {
        r.frame();
        if let Some(m) = &r.cad.moving {
            z.push(m.comps[1].delta.1.z);
            assert_eq!(m.comps[0].delta.1, DVec3::ZERO, "the other one stays");
        }
        assert!(z.len() < 2000);
    }
    assert!(z.len() > 10 && z[0] < -70.0 && z.last().unwrap().abs() < 0.5, "{z:?}");
    assert!(z.windows(2).all(|w| w[0] <= w[1] + 1e-9));
    r.clean();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_views_of_a_drawing_come_one_by_one() {
    let mut r = Rig::new();
    r.ok("box", json!({ "center": [0, 0, 5], "size": [60, 40, 10] }));
    let rx = r.begin("make_drawing", json!({}));
    let mut seen = 0;
    while rx.try_recv().is_err() {
        r.frame();
        if let Some(What::Views(l)) = r.p.show().map(|s| &s.what) {
            seen = l.len();
        }
    }
    assert!(seen >= 3, "{seen}");
    r.clean();
}
