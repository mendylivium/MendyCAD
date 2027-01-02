//! Views and tables of one group of an assembly (a network of pipes, a
//! route), the labels along its pipes, and a sheet for each.

use bevy_egui::egui;
use mendy_document::drawing::*;
use mendy_document::plot::text_width;
use mendy_document::*;

use super::layout::{self, Source};
use super::{Dwg, isometric, ui};
use crate::state::Cad;

/// Which bodies belong to the group.
pub fn members(asm: &assembly::Assembly, out: &mendy_kernel::BuildOutput, name: &str) -> Vec<bool> {
    let ids: std::collections::HashSet<u32> = asm.members(name).into_iter().collect();
    out.labels.iter().map(|l| ids.contains(&l.comp)).collect()
}

/// The groups of the assembly drawn, then the features of plugins.
pub fn names(cad: &Cad) -> Vec<String> {
    let Some(a) = super::live_asm(cad) else { return vec![] };
    let mut out = a.groups();
    out.extend(a.plugin_features.iter().filter(|f| !f.suppressed && !out.contains(&f.name)).map(|f| f.name.clone()).collect::<Vec<_>>());
    out
}

/// The features of plugins (routes) alone.
pub fn routes(cad: &Cad) -> Vec<String> {
    super::live_asm(cad).map_or(vec![], |a| a.plugin_features.iter().filter(|f| !f.suppressed && a.members(&f.name).len() > 1).map(|f| f.name.clone()).collect())
}

/// Size and middle of what a view of the group shows.
pub fn extent(cad: &Cad, right: DVec3, up: DVec3, only: Option<&str>) -> (DVec2, DVec2) {
    let (Some(name), Some(asm)) = (only, super::live_asm(cad)) else { return super::extent(cad, right, up) };
    let inside = members(asm, &cad.out, name);
    let (mut a, mut b) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
    for e in cad.out.edges.iter().filter(|e| inside.get(e.solid).copied().unwrap_or(false)) {
        for p in &e.points {
            let q = DVec2::new(p.dot(right), p.dot(up));
            (a, b) = (a.min(q), b.max(q));
        }
    }
    if a.is_finite() { (b - a, (a + b) / 2.0) } else { super::extent(cad, right, up) }
}

/// A label along a pipe: where its middle is on the sheet, how it is
/// turned, and which way the arrow beside it points.
pub struct Along {
    pub text: String,
    pub at: DVec2,
    pub angle: f64,
    /// The arrow for the flow, from and to.
    pub arrow: Option<(DVec2, DVec2)>,
    /// From the label to its pipe, when it has no room there.
    pub leader: Option<(DVec2, DVec2)>,
}

/// How far a run falls from its start, in percent; None when it stands.
fn fall(a: DVec3, b: DVec3) -> Option<f64> {
    let d = b - a;
    let level = DVec2::new(d.x, d.z).length();
    // (Steeper than one in two it is a pipe that goes down, not one that falls.)
    (level > 1e-6 && d.y.abs() < level * 0.5).then(|| -d.y / level * 100.0)
}

fn percent(x: f64) -> String {
    let t = format!("{:.2}", x.abs());
    format!("{} %", t.trim_end_matches('0').trim_end_matches('.'))
}

/// A pipe in a view: its ends in the assembly, what is said of it, and half
/// its thickness.
struct Run {
    a: DVec3,
    b: DVec3,
    size: Option<String>,
    length: Option<String>,
    half: f64,
}

/// The pipes that a view shows, the long ones first: they choose their
/// places first.
fn runs(s: &Source, w: &View) -> Vec<Run> {
    let Some(asm) = s.asm else { return vec![] };
    let mut runs: Vec<Run> = vec![];
    for c in asm.comps.iter().filter(|c| !c.hidden && !c.suppressed && w.only.as_ref().is_none_or(|n| asm.belongs(c, n))) {
        let Some(slot) = asm.slot(c.part).filter(|x| x.sub.is_none()) else { continue };
        let doc = &slot.doc;
        let Some((a, b)) = doc.run else { continue };
        // The largest circle of its sketches is its outside.
        let round = |k: &FeatureKind| if let FeatureKind::Sketch { sketch, .. } = k { (0..sketch.entities.len()).filter_map(|e| sketch.radius(e)).fold(0.0, f64::max) } else { 0.0 };
        let half = doc.features.iter().map(|f| round(&f.kind)).fold(0.0, f64::max).min(a.distance(b) / 2.0);
        runs.push(Run { a: c.pose.point(a), b: c.pose.point(b), size: slot.prop("Size"), length: slot.prop("Length"), half });
    }
    runs.sort_by(|x, y| y.a.distance(y.b).total_cmp(&x.a.distance(x.b)));
    runs
}

/// Where balloons of a view with labelled pipes go: each as near to what it
/// points at as there is room, off the pipes, their labels and the others.
/// `free` tells whether a place on the sheet can be used at all.
pub fn beside(s: &Source, sheet: &Sheet, w: &View, th: f64, targets: &[DVec2], free: &dyn Fn(DVec2) -> bool) -> Vec<DVec2> {
    let k = sheet.scale_of(w);
    let pipes: Vec<(DVec2, DVec2, f64)> = runs(s, w).iter().map(|r| (w.to_sheet(w.flat(r.a), k), w.to_sheet(w.flat(r.b), k), r.half * k)).collect();
    // (A few points along each label.)
    let words: Vec<DVec2> = labels(s, sheet, w, th).iter().flat_map(|l| {
        let (along, wide) = (DVec2::from_angle(l.angle), text_width(&l.text, th));
        (0..=4).map(move |n| l.at + along * wide * (n as f64 / 4.0 - 0.5))
    }).collect();
    let mut out: Vec<DVec2> = vec![];
    for t in targets {
        let mut best = (f64::INFINITY, *t + DVec2::splat(14.0));
        for (far, turn) in [13.0, 17.0, 22.0, 28.0, 36.0].into_iter().flat_map(|d| (0..24).map(move |n| (d, n as f64 * std::f64::consts::TAU / 24.0))) {
            let dir = DVec2::from_angle(turn);
            let at = *t + dir * far;
            if !free(at) {
                continue;
            }
            // A balloon is some 4 mm round its middle.
            let mut cost = far;
            cost += pipes.iter().map(|(a, b, half)| (half + 6.0 - away(at, *a, *b)).max(0.0) * 8.0).sum::<f64>();
            cost += words.iter().map(|x| (7.0 - x.distance(at)).max(0.0) * 6.0 + (2.5 - away(*x, *t, at)).max(0.0) * 4.0).sum::<f64>();
            cost += out.iter().zip(targets).map(|(o, to)| (10.0 - o.distance(at)).max(0.0) * 20.0 + (5.5 - away(at, *o, *to)).max(0.0) * 6.0).sum::<f64>();
            // Its line rather not along a pipe.
            cost += pipes.iter().filter(|(a, b, half)| away(*t, *a, *b) < half + 3.0 && ((*b - *a).normalize_or_zero().dot(dir)).abs() > 0.94).count() as f64 * 8.0;
            if cost < best.0 {
                best = (cost, at);
            }
        }
        out.push(best.1);
    }
    out
}

/// The labels of a view, each clear of the others where there is room.
pub fn labels(s: &Source, sheet: &Sheet, w: &View, th: f64) -> Vec<Along> {
    if w.labels.none() {
        return vec![];
    }
    let k = sheet.scale_of(w);
    let runs = runs(s, w);
    let mut out: Vec<Along> = vec![];
    let mut taken: Vec<(DVec2, DVec2)> = vec![];
    // The pipes themselves, which a label that stands off keeps clear of.
    let lines: Vec<(DVec2, DVec2)> = runs.iter().map(|r| (w.to_sheet(w.flat(r.a), k), w.to_sheet(w.flat(r.b), k))).collect();
    for (i, Run { a, b, size, length, half }) in runs.iter().enumerate() {
        // Off the edge of the pipe, which may be thick on the sheet.
        let off = half * k + th * 0.95;
        let (p, q) = lines[i];
        let mut said: Vec<String> = vec![];
        if w.labels.size {
            said.extend(size.as_ref().map(|t| s.num(t)));
        }
        if w.labels.length {
            said.push(s.num(&length.clone().unwrap_or_else(|| layout::fmt_len(a.distance(*b), 0))));
        }
        let slope = fall(*a, *b).filter(|x| x.abs() > 0.005);
        if let (true, Some(x)) = (w.labels.slope, slope) {
            said.push(s.num(&percent(x)));
        }
        let text = said.join(" - ");
        let long = p.distance(q);
        // Seen along itself: a circle, with nothing to write along.
        if long < th * 0.8 {
            continue;
        }
        let along = (q - p) / long;
        // Read from the left, or from below.
        let read = if along.x < -1e-6 || (along.x.abs() <= 1e-6 && along.y < 0.0) { -along } else { along };
        let up = read.perp();
        // Down a slope; else the way the route was drawn.
        let flow = if slope.is_some_and(|x| x < 0.0) { -along } else { along };
        let arrow = |m: DVec2| w.labels.flow.then(|| {
            let half = (long * 0.35).min(th * 1.6);
            (m - flow * half, m + flow * half)
        });
        if text.is_empty() {
            out.push(Along { text, at: p.lerp(q, 0.5), angle: read.to_angle(), arrow: arrow(p.lerp(q, 0.5) - up * (half * k + th * 0.7)), leader: None });
            continue;
        }
        let wide = text_width(&text, th);
        // The box of the text around a place, a little less than it, so
        // that ones at the end of each other are apart.
        let hull = |at: DVec2| {
            let (x, y) = (read * wide / 2.0, up * th / 2.0);
            let c = [at + x + y, at + x - y, at - x + y, at - x - y];
            c.iter().fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(l, h), p| (l.min(*p), h.max(*p)))
        };
        let paper = sheet.paper.size();
        let cost = |at: DVec2, beside: bool| {
            let (lo, hi) = hull(at);
            let over: f64 = taken.iter().map(|(a, b)| (hi.min(*b) - lo.max(*a)).max(DVec2::ZERO)).map(|d| d.x * d.y).sum();
            // Pipes that run through it, by a few points along it.
            let points = (0..=6).map(|n| at + read * wide * (n as f64 / 6.0 - 0.5));
            let hit = points.filter(|x| lines.iter().enumerate().any(|(j, (a, b))| (j != i || !beside) && away(*x, *a, *b) < th * 0.5 + runs[j].half * k)).count();
            let out = if lo.x < 6.0 || lo.y < 6.0 || hi.x > paper.x - 6.0 || hi.y > paper.y - 6.0 { 500.0 } else { 0.0 };
            over * 4.0 + hit as f64 * th + out
        };
        let mut best: Option<(f64, DVec2, bool)> = None;
        let offer = |best: &mut Option<(f64, DVec2, bool)>, at: DVec2, beside: bool, extra: f64| {
            let c = cost(at, beside) + extra;
            if best.is_none_or(|b| c < b.0 - 1e-9) {
                *best = Some((c, at, beside));
            }
        };
        if wide < long * 1.05 {
            for (n, t) in [0.5, 0.35, 0.65].into_iter().enumerate() {
                offer(&mut best, p.lerp(q, t) + up * off, true, n as f64 * 0.1);
                offer(&mut best, p.lerp(q, t) - up * off, true, 0.05 + n as f64 * 0.1);
            }
        }
        if best.is_none_or(|b| b.0 > 1.0) {
            // No room on it: farther off, with a line to it.
            for (n, f) in [2.6, 4.0, 5.5, 7.5, 10.0].into_iter().enumerate() {
                for side in [1.0, -1.0] {
                    for shift in [0.0, 0.7, -0.7] {
                        offer(&mut best, p.lerp(q, 0.5) + up * side * (half * k + th * f) + read * wide * shift, false, 1.5 + n as f64);
                    }
                }
            }
        }
        let Some((_, at, beside)) = best else { continue };
        taken.push(hull(at));
        let mid = p.lerp(q, 0.5);
        let side = if (at - mid).dot(up) > 0.0 { 1.0 } else { -1.0 };
        let leader = (!beside).then(|| (mid, at - up * side * th * 0.8));
        // On the other side of the pipe.
        out.push(Along { text, at, angle: read.to_angle(), arrow: arrow(mid - up * side * (half * k + th * 0.7)), leader });
    }
    out
}

/// From a point to a piece of a line.
fn away(x: DVec2, a: DVec2, b: DVec2) -> f64 {
    let d = b - a;
    let t = ((x - a).dot(d) / d.length_squared().max(1e-12)).clamp(0.0, 1.0);
    x.distance(a + d * t)
}

/// A sheet for each of these groups or routes: seen from the corner, as
/// large as the sheet takes it, the cut length on each pipe, the fittings
/// numbered, and its own table with those numbers. The names of the sheets.
pub fn sheets(cad: &mut Cad, kernel: &mendy_kernel::Kernel, names: &[String]) -> Result<Vec<String>, String> {
    let mut dwg = cad.drawing.take().ok_or("There is no drawing: use make_drawing first.")?;
    let before = dwg.d.clone();
    let made = make(&mut dwg, cad, kernel, names);
    if made.is_ok() {
        dwg.undo.push(before);
        dwg.redo.clear();
        dwg.dirty = true;
    } else {
        dwg.d = before;
    }
    cad.drawing = Some(dwg);
    made
}

fn make(dwg: &mut Dwg, cad: &mut Cad, kernel: &mendy_kernel::Kernel, names: &[String]) -> Result<Vec<String>, String> {
    let made = names.iter().map(|n| one(dwg, cad, kernel, n)).collect::<Result<Vec<_>, _>>();
    dwg.sel.clear();
    dwg.laid = None;
    dwg.fit = true;
    made
}

/// Group Sheets: which routes and groups get a sheet.
pub fn window(ctx: &egui::Context, dwg: &mut Dwg, cad: &mut Cad, kernel: &mendy_kernel::Kernel) {
    let Some(mut on) = dwg.group_sheets.take() else { return };
    let names = names(cad);
    let (mut open, mut ok, mut cancel) = (true, false, false);
    egui::Window::new("Group Sheets").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
        ui.set_width(320.0);
        ui.label("A sheet for each of these: an isometric view, the length on each pipe, the fittings numbered, and its own table.");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.small_button("All").clicked() {
                on = names.clone();
            }
            if ui.small_button("None").clicked() {
                on.clear();
            }
        });
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for n in &names {
                let mut x = on.contains(n);
                if ui.checkbox(&mut x, n.as_str()).changed() {
                    if x { on.push(n.clone()) } else { on.retain(|o| o != n) }
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ok = ui.add_enabled(!on.is_empty(), egui::Button::new("OK")).clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if ok {
        let chosen: Vec<String> = names.into_iter().filter(|n| on.contains(n)).collect();
        if let Err(e) = make(dwg, cad, kernel, &chosen) {
            cad.set_status(e);
        }
    } else if open && !cancel {
        dwg.group_sheets = Some(on);
    }
}

fn one(dwg: &mut Dwg, cad: &mut Cad, kernel: &mendy_kernel::Kernel, name: &str) -> Result<String, String> {
    if !super::live_asm(cad).is_some_and(|a| !a.members(name).is_empty()) {
        return Err(format!("There is no group or route {name}. There are: {}.", names(cad).join(", ")));
    }
    let first = dwg.d.sheet().clone();
    let mut s = Sheet::new(name);
    (s.paper, s.third_angle, s.title, s.format) = (first.paper, first.third_angle, first.title.clone(), first.format.clone());
    // (Of a size that a table and a picture of some length fit on.)
    if matches!(s.paper, Paper::A4 | Paper::Letter) {
        let paper = if s.paper == Paper::A4 { Paper::A3 } else { Paper::Tabloid };
        s.refit(|s| s.paper = paper);
    }
    dwg.d.sheets.push(s);
    dwg.d.active = dwg.d.sheets.len() - 1;
    let table = Kind::GroupTable { group: name.to_string() };
    let extent_of_table = {
        let src = Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: super::live_asm(cad), mass: 0.0, format: false, models: &dwg.models };
        layout::table_extent(&layout::group_rows(&src, name), dwg.d.text * 0.85)
    };
    let sheet = dwg.d.sheet();
    let (paper, m) = (sheet.paper.size(), sheet.margin() + 4.0);
    ui::add(dwg, None, DVec2::new(m, paper.y - m), table);
    let (right, up) = isometric();
    let (size, middle) = extent(cad, right, up, Some(name));
    // Beside the table or under it, whichever leaves the larger view, and
    // above the title block; with room for the balloons around.
    let block = ui::block_box(dwg.d.sheet()).map_or(m, |b| b.1.y + 6.0);
    let round = DVec2::splat(26.0);
    let beside = (DVec2::new(m + extent_of_table.x + 6.0, block), DVec2::new(paper.x - m, paper.y - m));
    let under = (DVec2::new(m, block), DVec2::new(paper.x - m, paper.y - m - extent_of_table.y - 6.0));
    let fits = |(lo, hi): (DVec2, DVec2)| {
        let room = (hi - lo - round).max(DVec2::splat(5.0));
        FILLING.iter().map(|f| 1.0 / f).find(|k| size.x * k <= room.x && size.y * k <= room.y).unwrap_or(1.0 / 1000.0)
    };
    let place = if fits(beside) >= fits(under) { beside } else { under };
    let k = fits(place);
    dwg.d.sheet_mut().scale = if k >= 1.0 { (k, 1.0) } else { (1.0, (1.0 / k * 1e6).round() / 1e6) };
    let mut w = dwg.d.new_view(ViewKind::Model, None, right, up, (place.0 + place.1) / 2.0 - middle * k);
    w.only = Some(name.to_string());
    w.labels = PipeLabels { length: true, ..Default::default() };
    dwg.d.sheet_mut().views.push(w);
    dwg.refresh(cad, kernel);
    ui::add_bodies(dwg, cad, false, true, false);
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fall_is_told_in_percent() {
        let at = |x: f64, y: f64| DVec3::new(x, y, 0.0);
        assert_eq!(fall(at(0.0, 10.0), at(1000.0, 0.0)).map(percent).as_deref(), Some("1 %"));
        assert_eq!(fall(at(0.0, 0.0), at(800.0, 12.0)).map(|x| (x < 0.0, percent(x))), Some((true, "1.5 %".into())));
        assert_eq!(fall(at(0.0, 0.0), at(0.0, 500.0)), None);
    }
}
