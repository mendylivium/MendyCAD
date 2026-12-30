//! Beside the window buttons: Search Commands, Report a Bug, and whether a
//! newer version is out.

use std::sync::Mutex;

use bevy_egui::egui::{self, Align2, Color32, FontId, Stroke, pos2, vec2};

use crate::icons::paint;
use crate::state::Cad;

const INK: Color32 = Color32::from_rgb(60, 60, 60);
const BLUE: Color32 = Color32::from_rgb(0, 102, 204);
const ISSUES: &str = "https://github.com/mendylivium/MendyCAD/issues/new";
pub const DOWNLOAD: &str = "https://cad.mendyfi.site/#download";
pub const SEARCH_W: f32 = 210.0;

/// The newest release: not asked yet, being asked, its version, or unknown.
#[derive(Clone, Debug, PartialEq)]
pub enum Latest {
    Asking,
    Is(String),
    Unknown,
}

static LATEST: Mutex<Option<Latest>> = Mutex::new(None);

/// This version, or what it pretends to be for a test.
pub fn ours() -> &'static str {
    #[cfg(not(target_arch = "wasm32"))]
    return crate::updater::ours();
    #[cfg(target_arch = "wasm32")]
    env!("CARGO_PKG_VERSION")
}

pub fn latest() -> Latest {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or(Latest::Asking)
}

/// The version that is out, if it is newer than this one.
pub fn update() -> Option<String> {
    match latest() {
        Latest::Is(v) if newer(&v, ours()) => Some(v),
        _ => None,
    }
}

/// Ask GitHub in the background which version is the newest; once, or
/// `again` where that is not known yet.
pub fn check(again: bool) {
    {
        let mut l = LATEST.lock().unwrap_or_else(|e| e.into_inner());
        if l.is_some() && !(again && *l != Some(Latest::Asking)) {
            return;
        }
        *l = Some(Latest::Asking);
    }
    {
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::thread::spawn(|| {
                let agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(15))).user_agent("mendy-cad").build().new_agent();
                let got = agent
                    .get("https://api.github.com/repos/mendylivium/MendyCAD/releases/latest")
                    .call()
                    .ok()
                    .and_then(|mut r| r.body_mut().read_to_string().ok())
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .and_then(|v| crate::updater::parse(&v))
                    .map(|r| {
                        let v = r.version.clone();
                        crate::updater::remember(r);
                        v
                    });
                *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(got.map_or(Latest::Unknown, Latest::Is));
            });
        }
    }
}

/// "0.6.10" is newer than "0.6.9".
pub fn newer(theirs: &str, ours: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect() };
    parts(theirs) > parts(ours)
}

/// Beside the search box: the bug and the version.
const REST: f32 = 6.0 + 28.0 + 74.0;

/// How wide the tools are where there is `room` for them: on a narrow page
/// (a tablet) the search box gives way, not the version.
pub fn width(room: f32) -> f32 {
    (room - REST).clamp(110.0, SEARCH_W) + REST
}

/// Draw them in `r`, from its left.
pub fn tools(ui: &mut egui::Ui, cad: &mut Cad, r: egui::Rect) {
    let mut x = r.left();
    let row = |x: f32, w: f32| egui::Rect::from_min_size(pos2(x, r.center().y - 11.0), vec2(w, 22.0));
    let search = r.width() - REST;
    search_box(ui, cad, row(x, search));
    x += search + 6.0;
    // Report a bug.
    let b = row(x, 26.0);
    let resp = ui.interact(b, egui::Id::new("report_bug"), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(b, 3.0, Color32::from_rgb(208, 212, 219));
    }
    bug(ui.painter(), b.center());
    if resp.on_hover_text("Report a bug (opens GitHub)").clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(ISSUES));
    }
    x += 28.0;
    if crate::platform::WEB {
        // The page is always the version that is out: only which one it is.
        let v = row(x, 70.0);
        let resp = ui.interact(v, egui::Id::new("version_check"), egui::Sense::click());
        ui.painter().rect(v, 3.0, if resp.hovered() { Color32::from_rgb(208, 212, 219) } else { Color32::TRANSPARENT }, Stroke::new(1.0, Color32::from_rgb(200, 204, 210)), egui::StrokeKind::Inside);
        ui.painter().text(v.center(), Align2::CENTER_CENTER, env!("CARGO_PKG_VERSION"), FontId::proportional(11.5), INK);
        if resp.on_hover_text(concat!("Mendy CAD ", env!("CARGO_PKG_VERSION"), " in the browser. Click for more about it.")).clicked() {
            cad.about = true;
        }
        return;
    }
    check(false);
    let ours = ours();
    let newest = update();
    let update = newest.is_some();
    let (text, tip) = match (newest, latest()) {
        (Some(v), _) => (v.clone(), format!("Mendy CAD {v} is out; this is {ours}. Click to update.")),
        (_, Latest::Is(_)) => (ours.to_string(), format!("Mendy CAD {ours} is the newest version. Click for more about it.")),
        (_, Latest::Asking) => (ours.to_string(), "Looking for a newer version…".to_string()),
        (_, Latest::Unknown) => (ours.to_string(), "Whether a newer version is out is not known (offline?). Click to look again.".to_string()),
    };
    let v = row(x, 70.0);
    let resp = ui.interact(v, egui::Id::new("version_check"), egui::Sense::click());
    let fill = if update {
        if resp.hovered() { Color32::from_rgb(0, 84, 170) } else { BLUE }
    } else if resp.hovered() {
        Color32::from_rgb(208, 212, 219)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(v, 3.0, fill, if update { Stroke::NONE } else { Stroke::new(1.0, Color32::from_rgb(200, 204, 210)) }, egui::StrokeKind::Inside);
    if update {
        // The version and an arrow up, drawn: the font has no arrow.
        let p = ui.painter();
        let galley = p.layout_no_wrap(text, FontId::proportional(11.5), Color32::WHITE);
        let w = galley.size().x + 10.0;
        let left = v.center().x - w / 2.0;
        let (ax, cy) = (left + w - 3.0, v.center().y);
        p.galley(pos2(left, cy - galley.size().y / 2.0), galley, Color32::WHITE);
        let s = Stroke::new(1.3, Color32::WHITE);
        p.line_segment([pos2(ax, cy + 4.5), pos2(ax, cy - 4.0)], s);
        p.line_segment([pos2(ax - 3.0, cy - 1.0), pos2(ax, cy - 4.0)], s);
        p.line_segment([pos2(ax + 3.0, cy - 1.0), pos2(ax, cy - 4.0)], s);
    } else {
        ui.painter().text(v.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.5), INK);
    }
    if resp.on_hover_text(tip).clicked() {
        cad.about = true;
        if latest() == Latest::Unknown {
            check(true);
        }
    }
}

/// A small bug.
fn bug(p: &egui::Painter, c: egui::Pos2) {
    let s = Stroke::new(1.3, INK);
    p.add(egui::Shape::ellipse_stroke(c + vec2(0.0, 1.5), vec2(3.6, 4.8), s));
    p.circle_stroke(c + vec2(0.0, -4.5), 2.0, s);
    p.line_segment([c + vec2(0.0, -2.5), c + vec2(0.0, 6.0)], Stroke::new(1.0, INK));
    for dy in [-1.0, 1.8, 4.6] {
        p.line_segment([c + vec2(-3.4, dy), c + vec2(-6.5, dy - 1.6)], s);
        p.line_segment([c + vec2(3.4, dy), c + vec2(6.5, dy - 1.6)], s);
    }
}

/// The field to type in, and what matches under it.
fn search_box(ui: &mut egui::Ui, cad: &mut Cad, r: egui::Rect) {
    let id = egui::Id::new("search_commands");
    let mut q = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    let mut pick = ui.data(|d| d.get_temp::<usize>(id.with("pick"))).unwrap_or(0);
    ui.painter().rect(r, 3.0, Color32::WHITE, Stroke::new(1.0, Color32::from_rgb(190, 195, 203)), egui::StrokeKind::Inside);
    // The magnifier.
    let m = pos2(r.left() + 11.0, r.center().y - 1.0);
    ui.painter().circle_stroke(m, 4.0, Stroke::new(1.3, INK));
    ui.painter().line_segment([m + vec2(2.9, 2.9), m + vec2(6.0, 6.0)], Stroke::new(1.6, INK));
    let field = egui::Rect::from_min_max(pos2(r.left() + 20.0, r.top() + 1.0), pos2(r.right() - 4.0, r.bottom() - 1.0));
    let edit = ui.put(field, egui::TextEdit::singleline(&mut q).hint_text("Search commands").frame(egui::Frame::NONE).font(FontId::proportional(12.0)).id(id.with("edit")));
    let hits = crate::search::find(&q, 10);
    let (up, down, enter, escape) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
    if edit.changed() {
        pick = 0;
    }
    let focused = edit.has_focus() || edit.lost_focus();
    if focused && !hits.is_empty() {
        if down {
            pick = (pick + 1).min(hits.len() - 1);
        }
        if up {
            pick = pick.saturating_sub(1);
        }
    }
    let mut chosen = None;
    if focused && enter && !hits.is_empty() {
        chosen = hits.get(pick.min(hits.len() - 1)).cloned();
    }
    if escape {
        q.clear();
    }
    // What matches, under the field.
    if !q.trim().is_empty() && (edit.has_focus() || ui.ctx().memory(|mem| mem.focused().is_none())) {
        let area = egui::Area::new(id.with("hits")).order(egui::Order::Foreground).fixed_pos(pos2(r.left(), r.bottom() + 2.0)).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(330.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                if hits.is_empty() {
                    ui.label(egui::RichText::new("No command of this name here.").weak());
                }
                for (i, e) in hits.iter().enumerate() {
                    let (row, resp) = ui.allocate_exact_size(vec2(330.0, 34.0), egui::Sense::click());
                    if i == pick || resp.hovered() {
                        ui.painter().rect_filled(row, 2.0, Color32::from_rgb(214, 230, 248));
                    }
                    if let Some(icon) = e.icon {
                        paint(ui.painter(), egui::Rect::from_center_size(pos2(row.left() + 16.0, row.center().y), vec2(20.0, 20.0)), icon, e.enabled);
                    }
                    let ink = if e.enabled { Color32::from_rgb(25, 25, 25) } else { Color32::GRAY };
                    ui.painter().text(pos2(row.left() + 34.0, row.top() + 10.0), Align2::LEFT_CENTER, &e.label, FontId::proportional(12.5), ink);
                    let mut job = egui::text::LayoutJob::simple_singleline(e.tip.clone(), FontId::proportional(10.5), Color32::from_rgb(120, 126, 137));
                    job.wrap = egui::text::TextWrapping::truncate_at_width(290.0);
                    let g = ui.painter().layout_job(job);
                    ui.painter().galley(pos2(row.left() + 34.0, row.top() + 18.0), g, Color32::BLACK);
                    if resp.clicked() {
                        chosen = Some(e.clone());
                    }
                }
            });
        });
        // A click elsewhere closes it.
        if ui.input(|i| i.pointer.any_pressed()) && !edit.hovered() && !area.response.hovered() && !edit.has_focus() {
            q.clear();
        }
    }
    if let Some(e) = chosen {
        if e.enabled {
            crate::search::choose(&e);
            // Its tab to the front, where it is.
            if let Some(t) = e.tab.and_then(|t| crate::state::CmTab::ALL.get(t as usize)) {
                if !cad.in_assembly() && !cad.in_drawing {
                    cad.cm_tab = *t;
                    cad.plugin_tab = None;
                }
            }
        } else {
            cad.set_status(format!("{} cannot be used now.", e.label));
        }
        q.clear();
        edit.surrender_focus();
    }
    ui.data_mut(|d| {
        d.insert_temp(id, q);
        d.insert_temp(id.with("pick"), pick);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_search_box_gives_way() {
        assert_eq!(super::width(2000.0), super::SEARCH_W + super::REST);
        assert_eq!(super::width(270.0), 270.0);
        assert_eq!(super::width(0.0), 110.0 + super::REST);
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(super::newer("0.6.10", "0.6.9"));
        assert!(super::newer("0.7.0", "0.6.3"));
        assert!(!super::newer("0.6.3", "0.6.3"));
        assert!(!super::newer("0.6.2", "0.6.3"));
    }
}
