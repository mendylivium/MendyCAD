//! Where the time goes in real files (MENDY_PROFILE=1, MENDY_FILES=a.mendy:b.mendy).

#[test]
#[ignore]
fn profile_files() {
    let files = std::env::var("MENDY_FILES").unwrap_or_default();
    for path in files.split(':').filter(|p| !p.is_empty()) {
        let text = std::fs::read_to_string(path).unwrap();
        let doc = mendy_document::Document::from_json(&text).unwrap();
        let mut k = mendy_kernel::Kernel::new();
        let t = std::time::Instant::now();
        let out = k.rebuild(&doc, None);
        let all = t.elapsed().as_secs_f64() * 1000.0;
        println!("\n=== {path}: {} features, {:.0} ms, {} faces, {} triangles", doc.features.len(), all, out.faces.len(), out.mesh.indices.len() / 3);
        print!("{}", mendy_kernel::profile_report());
        let mut times: Vec<_> = out.times.iter().filter_map(|(id, ms)| doc.get(*id).map(|f| (f.name.clone(), *ms))).collect();
        times.sort_by(|a, b| b.1.total_cmp(&a.1));
        println!("slowest features: {:?}", times.iter().take(6).map(|(n, ms)| format!("{n} {ms:.0}")).collect::<Vec<_>>());
    }
}

/// How long an import takes, and the build after it (MENDY_IMPORT=file.stl).
#[test]
#[ignore]
fn profile_import() {
    let Ok(path) = std::env::var("MENDY_IMPORT") else { return };
    let bytes = std::fs::read(&path).unwrap();
    let ext = path.rsplit('.').next().unwrap().to_lowercase();
    let t = std::time::Instant::now();
    let i = mendy_kernel::import::read(&ext, &bytes).unwrap();
    println!("read: {:.0} ms, {} faces", t.elapsed().as_secs_f64() * 1000.0, i.faces);
    let mut doc = mendy_document::Document::new("Imported");
    doc.add_feature(mendy_document::FeatureKind::Extra(mendy_document::extra::Extra::Imported { file: path.clone(), data: i.data }));
    let mut k = mendy_kernel::Kernel::new();
    let t = std::time::Instant::now();
    let out = k.rebuild(&doc, None);
    println!("build: {:.0} ms, {} triangles", t.elapsed().as_secs_f64() * 1000.0, out.mesh.indices.len() / 3);
    print!("{}", mendy_kernel::profile_report());
}

/// Deleting a feature changes nothing above it (MENDY_FILES as above):
/// each feature in turn is deleted, and the features before it, their
/// sketches and where the sketches lie are compared.
#[test]
#[ignore]
fn delete_leaves_what_is_above() {
    use mendy_document::FeatureKind;
    let files = std::env::var("MENDY_FILES").unwrap_or_default();
    for path in files.split(':').filter(|p| !p.is_empty()) {
        let doc = mendy_document::Document::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut k = mendy_kernel::Kernel::new();
        let mut first = doc.clone();
        k.sync_converted(&mut first, None);
        let out0 = k.rebuild(&first, None);
        println!("\n=== {path}: {} features, errors before: {:?}", doc.features.len(), out0.errors.iter().map(|e| doc.get(*e.0).map(|f| f.name.clone())).collect::<Vec<_>>());
        for (i, f) in first.features.iter().enumerate() {
            if matches!(f.kind, FeatureKind::Sketch { .. }) {
                continue;
            }
            let mut d = first.clone();
            let gone = d.delete(f.id);
            let mut d2 = d.clone();
            let from = first.features[i..].iter().find_map(|g| d.index_of(g.id)).unwrap_or(d.features.len());
            let problems = k.sync_converted(&mut d2, Some(from));
            let out = k.rebuild(&d2, None);
            let mut changed = vec![];
            for g in d2.features.iter() {
                let Some(j) = first.index_of(g.id) else { continue };
                if j >= i {
                    continue;
                }
                if first.features[j] != *g {
                    changed.push(format!("{} (document)", g.name));
                }
                if let (Some(a), Some(b)) = (out0.frames.get(&g.id), out.frames.get(&g.id)) {
                    if a.origin.distance(b.origin) > 1e-9 || a.normal().distance(b.normal()) > 1e-9 {
                        changed.push(format!("{} (plane moved)", g.name));
                    }
                } else if out0.frames.contains_key(&g.id) {
                    changed.push(format!("{} (plane lost)", g.name));
                }
                if out.errors.contains_key(&g.id) && !out0.errors.contains_key(&g.id) {
                    changed.push(format!("{} (error)", g.name));
                }
            }
            let pts = |g: &mendy_document::Feature| match &g.kind {
                FeatureKind::Sketch { sketch, .. } => sketch.points.iter().map(|p| p.pos).collect::<Vec<_>>(),
                _ => vec![],
            };
            let later: Vec<String> = d2.features.iter().filter(|g| first.index_of(g.id).is_some_and(|j| j > i) && d.get(g.id).is_some_and(|o| pts(o) != pts(g))).map(|g| g.name.clone()).collect();
            println!("delete {:<18} gone {:?}; above changed {:?}; below moved {:?}; problems {}", f.name, gone, changed, later, problems.len());
        }
    }
}

/// Solving a sketch that is solved already moves nothing (as Undo does to
/// every sketch).
#[test]
#[ignore]
fn solving_again_moves_nothing() {
    use mendy_document::FeatureKind;
    let files = std::env::var("MENDY_FILES").unwrap_or_default();
    for path in files.split(':').filter(|p| !p.is_empty()) {
        let doc = mendy_document::Document::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut moved = vec![];
        for f in &doc.features {
            let FeatureKind::Sketch { sketch, .. } = &f.kind else { continue };
            let mut s = sketch.clone();
            s.solve();
            let most = s.points.iter().zip(&sketch.points).map(|(a, b)| a.pos.distance(b.pos)).fold(0.0f64, f64::max);
            if most > 1e-7 {
                moved.push(format!("{} {:.4} mm", f.name, most * 1000.0));
            }
        }
        println!("{path}: moved by solving {moved:?}");
    }
}

/// The errors each file has when built (MENDY_FILES as above).
#[test]
#[ignore]
fn errors_in_files() {
    let files = std::env::var("MENDY_FILES").unwrap_or_default();
    for path in files.split(':').filter(|p| !p.is_empty()) {
        let Ok(doc) = mendy_document::Document::from_json(&std::fs::read_to_string(path).unwrap()) else { continue };
        let out = mendy_kernel::Kernel::new().rebuild(&doc, None);
        let errs: Vec<String> = out.errors.iter().map(|(id, e)| format!("{}: {e}", doc.get(*id).map_or("?", |f| f.name.as_str()))).collect();
        if !errs.is_empty() || std::env::var("MENDY_SIZES").is_ok() {
            println!("{path}: {errs:?}; volume {:.1}, box {:?}, bodies {}", out.volume, out.bbox, out.bodies.len());
        }
    }
}

/// Bodies that come out broken (MENDY_FILES as above), and the first feature
/// after which a body is broken.
#[test]
#[ignore]
fn sound_bodies_in_files() {
    let files = std::env::var("MENDY_FILES").unwrap_or_default();
    let mut broken = vec![];
    for path in files.split(':').filter(|p| !p.is_empty()) {
        let Ok(doc) = mendy_document::Document::from_json(&std::fs::read_to_string(path).unwrap()) else { continue };
        let mut k = mendy_kernel::Kernel::new();
        k.rebuild(&doc, None);
        if k.unsound_bodies().is_empty() {
            continue;
        }
        // Feature by feature: where it begins.
        let mut first = String::from("?");
        for n in 1..=doc.features.len() {
            let mut d = doc.clone();
            d.rollback = Some(n);
            let mut k = mendy_kernel::Kernel::new();
            k.rebuild(&d, None);
            if !k.unsound_bodies().is_empty() {
                first = doc.features[n - 1].name.clone();
                break;
            }
        }
        println!("BROKEN {path}: after {first}");
        broken.push(path.to_string());
    }
    println!("{} broken files", broken.len());
}

/// What the app does on a rebuild of a file (MENDY_FILES, MENDY_PROFILE=1):
/// converted entities found, then the build; again with nothing changed; a
/// sketch (MENDY_SKETCH_NAME, else Sketch18) opened, edited twice and
/// closed. Each rebuild of a sketch edit must stay well under a frame.
#[test]
#[ignore]
fn profile_app_rebuild() {
    use mendy_document::FeatureKind;
    let files = std::env::var("MENDY_FILES").unwrap_or_default();
    for path in files.split(':').filter(|p| !p.is_empty()) {
        let mut doc = mendy_document::Document::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut k = mendy_kernel::Kernel::new();
        let step = |k: &mut mendy_kernel::Kernel, doc: &mut mendy_document::Document, upto: Option<usize>, what: &str| {
            let t = std::time::Instant::now();
            k.sync_converted_upto(doc, None, upto);
            let ts = t.elapsed().as_secs_f64() * 1000.0;
            let out = k.rebuild(doc, upto);
            println!("\n--- {what}: {:.0} ms (sync_converted {ts:.0} ms), {} faces, {} edges, errors {}", t.elapsed().as_secs_f64() * 1000.0, out.faces.len(), out.edges.len(), out.errors.len());
            print!("{}", mendy_kernel::profile_report());
        };
        step(&mut k, &mut doc, None, "open");
        step(&mut k, &mut doc, None, "again, nothing changed");
        // What a right click on a face asks: the feature that made it.
        let out = k.rebuild(&doc, None);
        let t = std::time::Instant::now();
        k.warm_traces(&doc);
        println!("\n--- traces warmed (on the loading thread): {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        for round in ["first", "again"] {
            let t = std::time::Instant::now();
            let made: Vec<_> = out.faces.iter().step_by(out.faces.len() / 8 + 1).map(|f| { let t = std::time::Instant::now(); let n = k.feature_of_face(&doc, f).and_then(|id| doc.get(id)).map(|f| f.name.clone()); (n, (t.elapsed().as_secs_f64() * 1000.0) as u32) }).collect();
            println!("\n--- feature of a face, 8 faces, {round}: {:.0} ms {made:?}", t.elapsed().as_secs_f64() * 1000.0);
        }
        // Editing a feature: its preview (as the app makes it), then OK.
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
        for f in doc.features.iter().filter(|f| !matches!(f.kind, FeatureKind::Sketch { .. })).map(|f| f.name.clone()).collect::<Vec<_>>() {
            let idx = doc.features.iter().position(|g| g.name == f).unwrap();
            let id = doc.features[idx].id;
            let t = std::time::Instant::now();
            let _ = k.preview(&doc, idx + 1);
            let tp = ms(t);
            let t = std::time::Instant::now();
            let shown = if k.tool_mesh(id).is_some() { "tool" } else if k.changed(&doc, idx).is_some() { "changed" } else { "body" };
            let tc = ms(t);
            let t = std::time::Instant::now();
            let _ = k.rebuild(&doc, None);
            println!("edit {f:<18} preview {tp:>5.0} ms, shown ({shown}) {tc:>5.0} ms, back {:>5.0} ms", ms(t));
            if shown == "changed" { print!("{}", mendy_kernel::profile_report()); }
        }
        let t = std::time::Instant::now();
        let _ = k.rebuild(&doc, Some(doc.features.len() / 2));
        let half = ms(t);
        let t = std::time::Instant::now();
        let _ = k.rebuild(&doc, None);
        println!("rollback to the middle {half:.0} ms, back {:.0} ms", ms(t));
        let t = std::time::Instant::now();
        let p = k.body_props();
        println!("mass properties {:.0} ms ({} bodies)", ms(t), p.len());
        let t = std::time::Instant::now();
        let json = doc.to_json();
        println!("save as text {:.0} ms, {} kB", ms(t), json.len() / 1024);
        let t = std::time::Instant::now();
        let n = k.edge_lines().len();
        println!("edge lines {:.0} ms ({n})", ms(t));
        let name = std::env::var("MENDY_SKETCH_NAME").unwrap_or("Sketch18".into());
        let i = doc.features.iter().position(|f| f.name == name).unwrap();
        step(&mut k, &mut doc, Some(i + 1), "sketch opened");
        for n in 0..2 {
            let FeatureKind::Sketch { sketch, .. } = &mut doc.features[i].kind else { panic!() };
            let p = sketch.points.iter().position(|p| !p.deleted).unwrap();
            sketch.points[p].pos.x += 0.5;
            step(&mut k, &mut doc, Some(i + 1), &format!("sketch edit {n}"));
        }
        step(&mut k, &mut doc, None, "sketch closed");
    }
}

/// A plate, and many circles on it extruded at once (as from a linear
/// sketch pattern): bosses and holes, and bosses with a second body beside.
#[test]
#[ignore]
fn many_circles() {
    use glam::DVec2;
    use mendy_document::sketch::{EntityKind, Sketch};
    use mendy_document::{Document, EndCondition, ExtrudeParams, FeatureKind, PlaneRef, StdPlane};
    let rect = |x: f64, w: f64, h: f64| {
        let mut s = Sketch::new();
        let p: Vec<_> = [(x, 0.0), (x + w, 0.0), (x + w, h), (x, h)].iter().map(|&(x, y)| s.add_point(DVec2::new(x, y))).collect();
        for i in 0..4 {
            s.add_line(p[i], p[(i + 1) % 4], false);
        }
        s
    };
    let sizes: Vec<usize> = std::env::var("MENDY_MANY").unwrap_or("10,20".into()).split(',').filter_map(|n| n.parse().ok()).collect();
    for n in sizes {
        for (what, cut, second, plate) in [("bosses", false, false, true), ("holes", true, false, true), ("bosses beside a second body", false, true, true), ("pins alone", false, false, false)] {
            let mut doc = Document::new("t");
            let side = n as f64 * 10.0;
            let mut block = |x: f64| {
                let sketch = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: rect(x, side, side) });
                doc.add_feature(FeatureKind::Extrude { sketch, cut: false, params: ExtrudeParams { depth: 5.0, ..Default::default() } });
            };
            if plate {
                block(0.0);
            }
            if second {
                block(side + 50.0);
            }
            let mut k = mendy_kernel::Kernel::new();
            k.rebuild(&doc, None);
            mendy_kernel::profile_report();
            let mut s = Sketch::new();
            for i in 0..n * n {
                let center = s.add_point(DVec2::new((i % n) as f64 * 10.0 + 5.0, (i / n) as f64 * 10.0 + 5.0));
                s.add_entity(EntityKind::Circle { center, radius: 3.0 }, false);
            }
            let sketch = doc.add_feature(FeatureKind::Sketch { plane: PlaneRef::Std(StdPlane::Front), sketch: s });
            let end = if cut { EndCondition::ThroughAll } else { EndCondition::Blind };
            let id = doc.add_feature(FeatureKind::Extrude { sketch, cut, params: ExtrudeParams { end, depth: 12.0, reverse: cut, ..Default::default() } });
            let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            let _ = k.preview(&doc, doc.features.len());
            let (a, t) = (ms(t), std::time::Instant::now());
            let _ = (k.tool_mesh(id), k.tool_lines(id));
            let (b, t) = (ms(t), std::time::Instant::now());
            let out = k.rebuild(&doc, None);
            println!("\n=== {} {what}: preview {a:.0} ms, its mesh {b:.0} ms, rebuild after {:.0} ms; {} faces, {} bodies, volume {:.3}, errors {:?}", n * n, ms(t), out.faces.len(), out.bodies.len(), out.volume, out.errors);
            print!("{}", mendy_kernel::profile_report().lines().take(14).map(|l| format!("{l}\n")).collect::<String>());
        }
    }
}
