//! Plugins to download: the catalog of the mendycad-plugins repository (an
//! index.json on its "catalog" release), installed into the user's plugin
//! folder; or a plugin's ZIP from a file.

use bevy_egui::egui;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// The catalog. MENDY_PLUGIN_INDEX names another (a URL or a file).
const INDEX: &str = "https://github.com/mendylivium/mendycad-plugins/releases/download/catalog/index.json";

/// How big a download may be.
const MOST: u64 = 300 << 20;

/// One plugin in the catalog.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub about: String,
    /// A PNG to show beside it.
    #[serde(default)]
    pub icon: String,
    /// The oldest Mendy CAD it works with.
    #[serde(default)]
    pub min_mendy: String,
    /// By system ("linux", "windows", "macos"): where its ZIP is.
    #[serde(default)]
    pub downloads: std::collections::BTreeMap<String, Download>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct Download {
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(serde::Deserialize)]
struct Index {
    #[serde(default)]
    plugins: Vec<Entry>,
}

#[derive(Clone)]
enum Catalog {
    Idle,
    Loading,
    Ready(Vec<Entry>),
    Failed(String),
}

struct Store {
    catalog: Catalog,
    /// Icons downloaded, by plugin id.
    icons: std::collections::BTreeMap<String, Vec<u8>>,
    /// The plugin being installed, by id, and how it went.
    busy: Option<String>,
    /// What the last install or removal did (or why it did not).
    said: Option<Result<String, String>>,
    /// The plugins changed: read the folders again.
    changed: bool,
    /// A plugin downloaded or picked, shown with what it asks for before
    /// it is installed.
    review: Option<Review>,
}

#[derive(Clone)]
struct Review {
    bytes: Vec<u8>,
    id: Option<String>,
    manifest: crate::plugins::Manifest,
    /// Its commands may be used by the AI.
    ai: bool,
}

static STORE: Mutex<Store> = Mutex::new(Store { catalog: Catalog::Idle, icons: std::collections::BTreeMap::new(), busy: None, said: None, changed: false, review: None });

fn store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    f(&mut STORE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// This system, as the catalog names it.
pub fn system() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

fn index_url() -> String {
    std::env::var("MENDY_PLUGIN_INDEX").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| INDEX.to_string())
}

/// A URL's bytes, or a file's: a relative one beside the index.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    if url.starts_with("http://") || url.starts_with("https://") {
        let agent = ureq::Agent::config_builder().timeout_connect(Some(std::time::Duration::from_secs(10))).timeout_per_read(Some(std::time::Duration::from_secs(60))).user_agent("mendy-cad").build().new_agent();
        let mut r = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
        return r.body_mut().with_config().limit(MOST).read_to_vec().map_err(|e| format!("{url}: {e}"));
    }
    let path = url.strip_prefix("file://").unwrap_or(url);
    let mut p = PathBuf::from(path);
    if p.is_relative() {
        let index = index_url();
        if !index.starts_with("http") {
            if let Some(dir) = Path::new(index.strip_prefix("file://").unwrap_or(&index)).parent() {
                p = dir.join(p);
            }
        }
    }
    std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))
}

/// A link in the index, as a URL to fetch: relative ones are beside it.
fn resolve(link: &str) -> String {
    if link.contains("://") || Path::new(link).is_absolute() {
        return link.to_string();
    }
    let index = index_url();
    if index.starts_with("http") {
        match index.rfind('/') {
            Some(i) => format!("{}/{link}", &index[..i]),
            None => link.to_string(),
        }
    } else {
        link.to_string()
    }
}

/// Reads the catalog in the background.
fn load() {
    store(|s| s.catalog = Catalog::Loading);
    std::thread::spawn(|| {
        let got = fetch(&index_url()).and_then(|b| serde_json::from_slice::<Index>(&b).map_err(|e| format!("The catalog could not be read: {e}")));
        match got {
            Ok(i) => {
                let entries = i.plugins;
                store(|s| s.catalog = Catalog::Ready(entries.clone()));
                for e in entries.iter().filter(|e| !e.icon.is_empty()) {
                    if let Ok(b) = fetch(&resolve(&e.icon)) {
                        store(|s| s.icons.insert(e.id.clone(), b));
                    }
                }
            }
            Err(e) => store(|s| s.catalog = Catalog::Failed(e)),
        }
    });
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn sha256(b: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(b))
}

/// Downloads and installs a plugin from the catalog, in the background.
fn install(e: Entry) {
    store(|s| {
        s.busy = Some(e.id.clone());
        s.said = None;
    });
    std::thread::spawn(move || {
        let r = (|| {
            let d = e.downloads.get(system()).ok_or_else(|| format!("{} has no download for {}.", e.name, system()))?;
            let bytes = fetch(&resolve(&d.url))?;
            if d.size > 0 && bytes.len() as u64 != d.size {
                return Err(format!("The download of {} was cut short or is not the one the catalog lists ({} bytes, not {}). Nothing was installed.", e.name, bytes.len(), d.size));
            }
            if !d.sha256.is_empty() && !sha256(&bytes).eq_ignore_ascii_case(&d.sha256) {
                return Err(format!("The download of {} is not the one the catalog lists (its checksum differs). Nothing was installed.", e.name));
            }
            let manifest = manifest_of(&bytes)?;
            Ok(Review { bytes, id: Some(e.id.clone()), manifest, ai: true })
        })();
        store(|s| {
            s.busy = None;
            match r {
                Ok(review) => s.review = Some(review),
                Err(e) => s.said = Some(Err(e)),
            }
        });
    });
}

/// The plugin.json of a plugin's ZIP: where it is in it, and what it says.
fn zip_manifest(files: &[(String, Vec<u8>)]) -> Result<(String, crate::plugins::Manifest), String> {
    let manifest = files
        .iter()
        .filter(|(n, _)| n == "plugin.json" || n.ends_with("/plugin.json"))
        .min_by_key(|(n, _)| n.matches('/').count())
        .ok_or("There is no plugin.json in the ZIP: it is not a plugin.")?;
    let prefix = manifest.0.strip_suffix("plugin.json").unwrap_or("").to_string();
    let m: crate::plugins::Manifest = serde_json::from_slice(&manifest.1).map_err(|e| format!("Its plugin.json could not be read: {e}"))?;
    if m.run.is_empty() {
        return Err("Its plugin.json names no program to run.".into());
    }
    Ok((prefix, m))
}

/// What a plugin's ZIP says it is, to be shown before it is installed.
pub fn manifest_of(bytes: &[u8]) -> Result<crate::plugins::Manifest, String> {
    let files = mendy_document::import::zip::files(bytes, "").ok_or("This is not a ZIP file that can be read.")?;
    Ok(zip_manifest(&files)?.1)
}

/// Installs a plugin the user agreed to, and keeps what was agreed.
fn install_reviewed(r: &Review) -> Result<String, String> {
    let root = crate::plugins::folder().ok_or("There is no folder for plugins.")?;
    let (name, dir) = install_zip(&r.bytes, &root, r.id.as_deref())?;
    let key = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    crate::plugins::grants::grant(&key, &r.manifest, r.ai);
    Ok(name)
}

/// Unpacks a plugin's ZIP into `root`, in a folder named `id` (or after the
/// plugin): its plugin.json may be at the top or in one folder. Gives its
/// name and folder.
pub fn install_zip(bytes: &[u8], root: &Path, id: Option<&str>) -> Result<(String, PathBuf), String> {
    let files = mendy_document::import::zip::files(bytes, "").ok_or("This is not a ZIP file that can be read.")?;
    let (prefix, m) = zip_manifest(&files)?;
    let slug = |s: &str| -> String {
        let t: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        t.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
    };
    let folder = match id {
        Some(id) if !slug(id).is_empty() => slug(id),
        _ => {
            let from_dir = prefix.trim_end_matches('/').rsplit('/').next().map(slug).unwrap_or_default();
            if from_dir.is_empty() { slug(&m.name) } else { from_dir }
        }
    };
    if folder.is_empty() {
        return Err("The plugin has no name.".into());
    }
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let target = root.join(&folder);
    let fresh = root.join(format!(".{folder}.new"));
    let _ = std::fs::remove_dir_all(&fresh);
    std::fs::create_dir_all(&fresh).map_err(|e| e.to_string())?;
    let r = (|| {
        for (name, data) in &files {
            let Some(rel) = name.strip_prefix(&prefix) else { continue };
            if rel.is_empty() || rel.ends_with('/') {
                continue;
            }
            // Only plain paths inside the folder.
            let rp = Path::new(rel);
            if rp.components().any(|c| !matches!(c, Component::Normal(_))) {
                return Err(format!("The ZIP has a file outside its folder ({name}). Nothing was installed."));
            }
            let out = fresh.join(rp);
            if let Some(p) = out.parent() {
                std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            std::fs::write(&out, data).map_err(|e| format!("{}: {e}", out.display()))?;
        }
        // ZIPs keep no permissions: the program must be able to run.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let prog = fresh.join(&m.run[0]);
            if prog.is_file() {
                let _ = std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755));
            }
        }
        Ok(())
    })();
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(e);
    }
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("The old {} could not be taken away: {e}", m.name))?;
    }
    std::fs::rename(&fresh, &target).map_err(|e| e.to_string())?;
    Ok((m.name, target))
}

/// Whether the plugin is one of the user's (not one that came with Mendy).
fn removable(p: &crate::plugins::Plugin) -> bool {
    crate::plugins::folder().is_some_and(|f| p.dir.starts_with(f))
}

/// The catalog entry of an installed plugin.
fn entry_of<'a>(entries: &'a [Entry], p: &crate::plugins::Plugin) -> Option<&'a Entry> {
    let dir = p.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    entries.iter().find(|e| e.id == dir || e.name == p.manifest.name)
}

fn icon_texture(ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
    let bytes = store(|s| s.icons.get(id).cloned())?;
    crate::home::picture(ctx, &format!("plugin-store-{id}"), &bytes)
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab {
    #[default]
    Installed,
    Available,
}

/// One plugin's card: picture, name, version and author, what it does, and its buttons.
fn card(ui: &mut egui::Ui, pic: impl FnOnce(&mut egui::Ui, egui::Rect), title: &str, by: &str, about: &str, buttons: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style()).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
            pic(ui, r);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(title).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), buttons);
                });
                if !by.is_empty() {
                    ui.label(egui::RichText::new(by).weak().size(11.0));
                }
                if !about.is_empty() {
                    ui.label(about);
                }
            });
        });
    });
}

/// Options ▸ Plugins: what is installed, and what can be.
pub fn page(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let tab_id = egui::Id::new("plugin_store_tab");
    let mut tab: Tab = ctx.data_mut(|d| d.get_temp(tab_id).unwrap_or_default());
    let changed = store(|s| std::mem::take(&mut s.changed));
    if changed {
        crate::plugins::reload();
    }
    let (catalog, busy, said) = store(|s| (s.catalog.clone(), s.busy.clone(), s.said.clone()));
    if busy.is_some() || matches!(catalog, Catalog::Loading) {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    ui.horizontal(|ui| {
        ui.selectable_value(&mut tab, Tab::Installed, "Installed");
        ui.selectable_value(&mut tab, Tab::Available, "Available");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(busy.is_none(), egui::Button::new("Install from File…")).on_hover_text("A plugin's ZIP, with its plugin.json").clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("Plugin (ZIP)", &["zip"]).pick_file() {
                    let r = std::fs::read(&f).map_err(|e| e.to_string()).and_then(|bytes| manifest_of(&bytes).map(|manifest| Review { bytes, id: None, manifest, ai: true }));
                    store(|s| match r {
                        Ok(review) => s.review = Some(review),
                        Err(e) => s.said = Some(Err(e)),
                    });
                }
            }
        });
    });
    ctx.data_mut(|d| d.insert_temp(tab_id, tab));
    // Before it is installed: what it asks for.
    if let Some(mut r) = store(|s| s.review.clone()) {
        let (mut yes, mut no) = (false, false);
        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let m = &r.manifest;
            let by = [m.version.as_str(), m.author.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            ui.label(egui::RichText::new(format!("Install {}?", m.name)).strong().size(15.0));
            if !by.is_empty() {
                ui.label(egui::RichText::new(by).weak().size(11.0));
            }
            if !m.about.is_empty() {
                ui.label(&m.about);
            }
            ui.add_space(4.0);
            ui.label("It asks to:");
            crate::plugins::grants::review(ui, m);
            if m.commands.iter().any(|c| c.ai) {
                ui.checkbox(&mut r.ai, "Let the AI assistant use its commands");
            }
            ui.horizontal(|ui| {
                yes = ui.add(egui::Button::new(egui::RichText::new("Install and Allow").strong()).fill(ui.visuals().selection.bg_fill)).clicked();
                no = ui.button("Cancel").clicked();
            });
        });
        if yes {
            let done = install_reviewed(&r);
            store(|s| {
                s.review = None;
                s.changed = true;
                s.said = Some(done.map(|name| format!("{name} is installed. Its commands are in the menus now.")));
            });
        } else if no {
            store(|s| s.review = None);
        } else {
            store(|s| s.review = Some(r));
        }
        ui.add_space(6.0);
    }
    if let Some(said) = &said {
        let (text, color) = match said {
            Ok(t) => (t.as_str(), egui::Color32::from_rgb(70, 170, 90)),
            Err(t) => (t.as_str(), egui::Color32::from_rgb(220, 70, 60)),
        };
        ui.label(egui::RichText::new(text).color(color));
    }
    ui.separator();

    let entries = match &catalog {
        Catalog::Ready(e) => e.clone(),
        _ => vec![],
    };
    match tab {
        Tab::Installed => {
            let plugins = crate::plugins::plugins();
            crate::plugins::installed_header(ui);
            if plugins.is_empty() {
                ui.label(egui::RichText::new("No plugins yet. Find some under Available.").weak());
            }
            for p in &plugins {
                let m = &p.manifest;
                let title = if m.version.is_empty() { m.name.clone() } else { format!("{}  {}", m.name, m.version) };
                let by = if removable(p) { m.author.clone() } else if m.author.is_empty() { "Came with Mendy CAD".into() } else { format!("{} · came with Mendy CAD", m.author) };
                let newer = entry_of(&entries, p).filter(|e| crate::topbar::newer(&e.version, &m.version) && e.downloads.contains_key(system())).cloned();
                card(
                    ui,
                    |ui, r| {
                        if !crate::plugins::draw_plugin_icon(ui, p, r) {
                            crate::icons::paint(ui.painter(), r, crate::icons::Icon::Part, true);
                        }
                    },
                    &title,
                    &by,
                    &m.about,
                    |ui| {
                        if removable(p) && ui.add_enabled(busy.is_none(), egui::Button::new("Remove")).clicked() {
                            let r = std::fs::remove_dir_all(&p.dir).map_err(|e| format!("{} could not be removed: {e}", m.name));
                            if r.is_ok() {
                                crate::plugins::grants::forget(&crate::plugins::grants::key(p));
                            }
                            store(|s| {
                                s.changed = true;
                                s.said = Some(r.map(|_| format!("{} is removed.", m.name)));
                            });
                        }
                        if let Some(e) = newer {
                            if ui.add_enabled(busy.is_none(), egui::Button::new(format!("Update to {}", e.version))).clicked() {
                                install(e);
                            }
                        }
                    },
                );
                for c in &m.commands {
                    let menu = if c.post_process() { "Post Process" } else { "Tools > Plugins" };
                    ui.label(egui::RichText::new(format!("    {}   ({menu})", c.title)).weak().size(11.0));
                }
                // What it may do, and whether the AI may use it.
                let granted = crate::plugins::grants::granted(p);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    if !granted {
                        ui.label(egui::RichText::new("Not allowed yet: asked the first time it is used.").weak().size(11.0));
                    } else if m.commands.iter().any(|c| c.ai) {
                        let mut ai = crate::plugins::grants::ai(p);
                        if ui.checkbox(&mut ai, egui::RichText::new("The AI assistant may use its commands").size(11.0)).changed() {
                            crate::plugins::grants::set_ai(p, ai);
                        }
                    }
                });
                egui::CollapsingHeader::new(egui::RichText::new("What it asks for").size(11.0)).id_salt(("plugin_asks", &p.dir)).show(ui, |ui| crate::plugins::grants::review(ui, m));
                ui.add_space(4.0);
            }
            crate::plugins::broken_list(ui);
        }
        Tab::Available => {
            let search_id = egui::Id::new("plugin_store_search");
            let mut search: String = ctx.data_mut(|d| d.get_temp(search_id).unwrap_or_default());
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut search).hint_text("Search plugins").desired_width(ui.available_width() - 80.0));
                if ui.add_enabled(!matches!(catalog, Catalog::Loading), egui::Button::new("Refresh")).clicked() {
                    load();
                }
            });
            ctx.data_mut(|d| d.insert_temp(search_id, search.clone()));
            match &catalog {
                Catalog::Idle => load(),
                Catalog::Loading => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Reading the catalog…");
                    });
                }
                Catalog::Failed(e) => {
                    ui.label(egui::RichText::new(format!("The catalog could not be read. {e}")).color(egui::Color32::from_rgb(220, 70, 60)));
                }
                Catalog::Ready(_) => {}
            }
            let installed = crate::plugins::plugins();
            let words: Vec<String> = search.to_lowercase().split_whitespace().map(str::to_string).collect();
            let shown: Vec<&Entry> = entries.iter().filter(|e| {
                let hay = format!("{} {} {}", e.name, e.about, e.author).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            }).collect();
            if matches!(catalog, Catalog::Ready(_)) && shown.is_empty() {
                ui.label(egui::RichText::new(if entries.is_empty() { "The catalog is empty." } else { "No plugin matches." }).weak());
            }
            for e in shown {
                let have = installed.iter().find(|p| entry_of(std::slice::from_ref(e), p).is_some());
                let by = if e.author.is_empty() { String::new() } else { e.author.clone() };
                let title = if e.version.is_empty() { e.name.clone() } else { format!("{}  {}", e.name, e.version) };
                let tex = icon_texture(&ctx, &e.id);
                card(
                    ui,
                    |ui, r| match &tex {
                        Some(t) => egui::Image::new(t).paint_at(ui, r),
                        None => crate::icons::paint(ui.painter(), r, crate::icons::Icon::Part, true),
                    },
                    &title,
                    &by,
                    &e.about,
                    |ui| {
                        let too_old = !e.min_mendy.is_empty() && crate::topbar::newer(&e.min_mendy, env!("CARGO_PKG_VERSION"));
                        if busy.as_deref() == Some(e.id.as_str()) {
                            ui.spinner();
                            ui.label("Installing…");
                        } else if !e.downloads.contains_key(system()) {
                            ui.label(egui::RichText::new(format!("Not for {}", system())).weak());
                        } else if too_old {
                            ui.label(egui::RichText::new(format!("Needs Mendy CAD {}", e.min_mendy)).weak());
                        } else {
                            let label = match have {
                                Some(p) if crate::topbar::newer(&e.version, &p.manifest.version) => format!("Update to {}", e.version),
                                Some(_) => "Installed ✔".into(),
                                None => "Install".into(),
                            };
                            let can = busy.is_none() && !(have.is_some() && label.starts_with("Installed"));
                            let mut b = egui::Button::new(&label);
                            if label == "Install" {
                                b = b.fill(ui.visuals().selection.bg_fill);
                            }
                            if ui.add_enabled(can, b).clicked() {
                                install(e.clone());
                            }
                        }
                    },
                );
                ui.add_space(4.0);
            }
        }
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new("A plugin is a program of its own. Mendy writes the model to a file, starts the program with a line of JSON and shows what it answers. What it asks for is shown before it is installed or first used. Only add plugins you trust.").weak().size(11.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ZIP with these files, stored (not compressed).
    pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = vec![];
        let mut dir = vec![];
        let crc = |b: &[u8]| {
            let mut c = 0xffff_ffffu32;
            for &x in b {
                c ^= x as u32;
                for _ in 0..8 {
                    c = if c & 1 != 0 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
                }
            }
            !c
        };
        for (name, data) in files {
            let at = out.len() as u32;
            let (n, len, c) = (name.len() as u16, data.len() as u32, crc(data));
            out.extend(b"PK\x03\x04");
            out.extend([20u8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(c.to_le_bytes());
            out.extend(len.to_le_bytes());
            out.extend(len.to_le_bytes());
            out.extend(n.to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(name.as_bytes());
            out.extend(*data);
            dir.extend(b"PK\x01\x02");
            dir.extend([20u8, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            dir.extend(c.to_le_bytes());
            dir.extend(len.to_le_bytes());
            dir.extend(len.to_le_bytes());
            dir.extend(n.to_le_bytes());
            dir.extend([0u8; 12]);
            dir.extend(at.to_le_bytes());
            dir.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend(&dir);
        out.extend(b"PK\x05\x06");
        out.extend([0u8; 4]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((dir.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0u8; 2]);
        out
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mendy-store-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const MANIFEST: &[u8] = br#"{"name":"Hello Plugin","version":"1.0","run":["hello"],"commands":[{"id":"hi","title":"Hi"}]}"#;

    #[test]
    fn a_zip_installs_and_replaces() {
        let root = temp("zip");
        // In a folder of its own.
        let z = zip(&[("hello/plugin.json", MANIFEST), ("hello/hello", b"#!/bin/sh\n"), ("hello/icons/a.png", b"png")]);
        let (name, dir) = install_zip(&z, &root, None).unwrap();
        assert_eq!(name, "Hello Plugin");
        assert_eq!(dir, root.join("hello"));
        assert!(dir.join("icons/a.png").is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(std::fs::metadata(dir.join("hello")).unwrap().permissions().mode() & 0o111 != 0);
        }
        let (plugins, _) = crate::plugins::read_folder(&root);
        assert_eq!(plugins.len(), 1);
        // At the top, by id: the old one goes.
        let z = zip(&[("plugin.json", MANIFEST), ("hello", b"two")]);
        let (_, dir) = install_zip(&z, &root, Some("hello")).unwrap();
        assert_eq!(std::fs::read(dir.join("hello")).unwrap(), b"two");
        assert!(!dir.join("icons").exists());
    }

    #[test]
    fn bad_zips_install_nothing() {
        let root = temp("bad");
        assert!(install_zip(b"not a zip", &root, None).is_err());
        assert!(install_zip(&zip(&[("readme.txt", b"x")]), &root, None).unwrap_err().contains("plugin.json"));
        let z = zip(&[("plugin.json", MANIFEST), ("../evil", b"x")]);
        assert!(install_zip(&z, &root, Some("hello")).unwrap_err().contains("outside"));
        assert!(!root.join("hello").exists());
        assert!(!root.parent().unwrap().join("evil").exists());
    }

    #[test]
    fn the_catalog_is_read() {
        let i: Index = serde_json::from_str(r#"{"plugins":[{"id":"keychain-generator","name":"Keychain Generator","version":"1.0.0","icon":"keychain-generator.png","downloads":{"linux":{"url":"keychain-generator-1.0.0-linux.zip","sha256":"ab"}}}]}"#).unwrap();
        assert_eq!(i.plugins[0].downloads["linux"].url, "keychain-generator-1.0.0-linux.zip");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
