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
