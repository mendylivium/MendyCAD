//! Split Table: a table too long for its sheet, in several pieces that are
//! moved by themselves, also to other sheets. A piece only knows the row it
//! begins with; it goes on to where the next one begins, so that no row is
//! lost when a piece is deleted.

use bevy::math::DVec2;
use bevy_egui::egui;
use mendy_document::drawing::{Item, Kind, Part, Sheet, Way};
use mendy_kernel::Kernel;

use super::layout::{self, GAP, Owner, Piece, Source};
use super::{Cad, Dwg};

/// Horizontal Auto Split is open.
#[derive(Clone, Debug)]
pub struct Ask {
    item: u32,
    most: f64,
    keep: bool,
    way: Way,
}

fn source<'a>(dwg: &'a Dwg, cad: &'a Cad) -> Source<'a> {
    Source { d: &dwg.d, views: &dwg.views, doc: &cad.doc, out: &cad.out, asm: super::live_asm(cad), mass: 0.0, format: false, models: &dwg.models }
}

/// The table chosen, if it is the only thing that is.
pub fn chosen(dwg: &Dwg) -> Option<u32> {
    let [Owner::Item(id)] = dwg.sel[..] else { return None };
    dwg.d.sheet().item(id).filter(|i| !dwg.format && super::ui::is_table(&i.kind)).map(|i| i.id)
}

/// What is drawn of a table on the sheet in front.
fn pieces(dwg: &Dwg, cad: &Cad, id: u32) -> Vec<Piece> {
    let s = source(dwg, cad);
    dwg.d.sheet().item(id).map(|i| layout::pieces(&s, dwg.d.sheet(), i)).unwrap_or_default()
}

/// How many rows under the head go on the sheet, from this height down to
/// its border or its title block.
fn room(sheet: &Sheet, top: f64, x: (f64, f64), row: f64) -> usize {
    let low = super::ui::block_box(sheet).filter(|b| b.0.x < x.1 && b.1.x > x.0).map_or(sheet.margin(), |b| b.1.y).max(sheet.margin()) + 4.0;
    (((top - low) / row + 1e-6).floor() as usize).saturating_sub(1).max(1)
}

/// The place of a table in a list of pieces (0: whole).
fn group(dwg: &Dwg, id: u32) -> Option<u32> {
    dwg.d.sheets.iter().flat_map(|s| &s.items).find(|i| i.id == id)?.part.map(|p| p.of)
}

/// The pieces of one table, in order: sheet, item and first row.
fn all(dwg: &Dwg, of: u32) -> Vec<(usize, u32, u32)> {
    let mut v: Vec<_> = dwg.d.sheets.iter().enumerate().flat_map(|(s, x)| x.items.iter().filter_map(move |i| i.part.filter(|p| p.of == of).map(|p| (s, i.id, p.from)))).collect();
    v.sort_by_key(|x| (x.2, x.1));
    v
}

fn is_split(dwg: &Dwg, id: u32) -> bool {
    group(dwg, id).is_some()
}

/// The piece begins with this row of the table (0: the first under the head)
/// and ends before this one; a new item for the rest, which is where `at` is.
fn cut(dwg: &mut Dwg, id: u32, row: usize, at: DVec2, most: Option<u32>, way: Way) -> Option<u32> {
    let i = dwg.d.sheet().item(id)?.clone();
    let of = i.part.map_or(id, |p| p.of);
    let new = dwg.d.new_id();
    let s = dwg.d.sheet_mut();
    let was = s.item_mut(id)?;
    was.part = Some(Part { of, from: i.part.map_or(0, |p| p.from), most: None, way });
    s.items.push(Item { id: new, pos: at, part: Some(Part { of, from: row as u32, most, way }), ..i });
    Some(new)
}

/// Where the next piece has room on the sheet.
fn way_for(dwg: &Dwg, a: &Piece) -> Way {
    let wide = a.size().x + GAP;
    if a.at.x + wide + a.size().x <= dwg.d.sheet().paper.size().x || a.at.x < wide { Way::Right } else { Way::Left }
}

/// How many of these items reach off the sheet in front.
fn off_sheet(dwg: &Dwg, cad: &Cad, ids: &[u32]) -> usize {
    let size = dwg.d.sheet().paper.size();
    ids.iter().filter(|id| pieces(dwg, cad, **id).iter().any(|p| p.at.x < 0.0 || p.at.x + p.size().x > size.x || p.at.y - p.size().y < 0.0)).count()
}

/// Split by the number of rows, to where there is room: how many pieces there
/// are then, and how many of them reach off the sheet.
pub fn by_rows(dwg: &mut Dwg, cad: &Cad, id: u32, most: usize) -> (usize, usize) {
    let way = pieces(dwg, cad, id).first().map_or(Way::Right, |a| way_for(dwg, a));
    let ids = auto(dwg, cad, id, most, true, way);
    (ids.len(), off_sheet(dwg, cad, &ids))
}

/// Split Horizontally Above or Below a row of the table.
fn at_row(dwg: &mut Dwg, cad: &Cad, id: u32, row: usize) {
    let p = pieces(dwg, cad, id);
    let (Some(a), Some(b)) = (p.first(), p.last()) else { return };
    if row <= a.first || row >= b.first + b.rows.len() - 1 {
        return;
    }
    let way = way_for(dwg, a);
    let most = dwg.d.sheet().item(id).and_then(|i| i.part).and_then(|x| x.most);
    let at = a.next(way);
    cut(dwg, id, row, at, most, way);
}

/// Horizontal Auto Split: so many rows in each piece. `keep`: a table that
/// grows is split further by itself. The pieces there are then.
pub fn auto(dwg: &mut Dwg, cad: &Cad, id: u32, most: usize, keep: bool, way: Way) -> Vec<u32> {
    let p = pieces(dwg, cad, id);
    let most = most.max(1);
    let Some(a) = p.first().cloned() else { return vec![id] };
    let n: usize = p.iter().map(|p| p.rows.len() - 1).sum();
    let keep = keep.then_some(most as u32);
    // Only the last piece takes more rows.
    let last = group(dwg, id).is_none_or(|of| all(dwg, of).last().is_some_and(|x| x.1 == id));
    let (mut ids, mut place) = (vec![id], a);
    place.rows.resize(most + 1, vec![]);
    for k in 1..n.div_ceil(most) {
        let at = place.next(way);
        let Some(new) = cut(dwg, ids[k - 1], place.first + most, at, None, way) else { break };
        ids.push(new);
        (place.at, place.first) = (at, place.first + most);
    }
    let end = *ids.last().unwrap();
    if let Some(i) = dwg.d.sheet_mut().item_mut(end) {
        match &mut i.part {
            Some(p) => p.most = keep.filter(|_| last),
            None => i.part = keep.map(|m| Part { of: id, from: 0, most: Some(m), way }),
        }
    }
    ids
}

/// Merge with Next: the rows of the piece after this one go back to it.
fn merge_next(dwg: &mut Dwg, id: u32) {
    let Some(of) = group(dwg, id) else { return };
    let list = all(dwg, of);
    let Some(next) = list.iter().position(|x| x.1 == id).and_then(|n| list.get(n + 1)) else { return };
    dwg.d.sheets[next.0].items.retain(|i| i.id != next.1);
    if list.len() == 2 {
        whole(dwg, id);
    }
}

/// Merge All: one table again, where its first piece is.
fn merge_all(dwg: &mut Dwg, id: u32) {
    let Some(of) = group(dwg, id) else { return };
    let list = all(dwg, of);
    for s in &mut dwg.d.sheets {
        s.items.retain(|i| i.id == list[0].1 || i.part.is_none_or(|p| p.of != of));
    }
    whole(dwg, list[0].1);
    dwg.sel.clear();
    if dwg.d.sheet().item(list[0].1).is_some() {
        dwg.sel.push(Owner::Item(list[0].1));
    }
}

fn whole(dwg: &mut Dwg, id: u32) {
    if let Some(i) = dwg.d.sheets.iter_mut().flat_map(|s| &mut s.items).find(|i| i.id == id) {
        i.part = None;
    }
}

/// A sheet like the one in front, without views.
fn sheet_like(dwg: &mut Dwg) -> usize {
    let first = dwg.d.sheet().clone();
    let name = (dwg.d.sheets.len() + 1..).map(|n| format!("Sheet{n}")).find(|n| dwg.d.sheets.iter().all(|s| s.name != *n)).unwrap();
    let mut s = Sheet::new(&name);
    (s.paper, s.third_angle, s.title, s.scale, s.format) = (first.paper, first.third_angle, first.title, first.scale, first.format);
    dwg.d.sheets.push(s);
    dwg.d.sheets.len() - 1
}

/// A piece on another sheet, at this place.
fn to_sheet(dwg: &mut Dwg, id: u32, sheet: usize, at: DVec2) {
    let s = dwg.d.sheet_mut();
    let Some(n) = s.items.iter().position(|i| i.id == id) else { return };
    let mut i = s.items.remove(n);
    i.pos = at;
    dwg.d.sheets[sheet].items.push(i);
}

/// The upper left corner for the first table of a sheet.
fn corner(sheet: &Sheet) -> DVec2 {
    DVec2::new(14.0, sheet.paper.size().y - 14.0)
}

/// A table on a sheet of its own, in as many pieces as it takes, side by
/// side and on further sheets. The names of those.
pub fn over_sheets(dwg: &mut Dwg, cad: &Cad, id: u32) -> Vec<String> {
    let front = dwg.d.active;
    let Some(p) = pieces(dwg, cad, id).into_iter().next() else { return vec![] };
    let (size, width) = (dwg.d.sheet().paper.size(), p.size().x);
    let most = room(dwg.d.sheet(), p.at.y, (p.at.x, size.x), 2.0 * p.h);
    if p.rows.len() - 1 <= most {
        return vec![];
    }
    let beside = (((size.x - 2.0 * p.at.x + GAP) / (width + GAP)) as usize).max(1);
    let ids = auto(dwg, cad, id, most, true, Way::Right);
    let (mut names, mut now) = (vec![], front);
    for (k, id) in ids.iter().enumerate().skip(beside) {
        if k % beside == 0 {
            now = sheet_like(dwg);
            names.push(dwg.d.sheets[now].name.clone());
        }
        to_sheet(dwg, *id, now, p.at + DVec2::X * ((k % beside) as f64 * (width + GAP)));
    }
    names
}

/// A table that is longer than its sheet goes on beside itself. How large it
/// is then.
pub fn beside_itself(dwg: &mut Dwg, cad: &Cad, id: u32) -> DVec2 {
    if let Some(p) = pieces(dwg, cad, id).first() {
        let most = room(dwg.d.sheet(), p.at.y, (0.0, f64::MAX), 2.0 * p.h);
        if p.rows.len() - 1 > most {
            if let Some(i) = dwg.d.sheet_mut().item_mut(id) {
                i.part = Some(Part { of: id, from: 0, most: Some(most as u32), way: Way::Right });
            }
        }
    }
    let all = pieces(dwg, cad, id);
    let Some(a) = all.first() else { return DVec2::ZERO };
    DVec2::new(all.last().unwrap().at.x + a.size().x - a.at.x, a.size().y)
}

/// What to say of a table that is longer than its sheet.
pub fn too_long(dwg: &Dwg, cad: &Cad) -> Option<String> {
    let s = source(dwg, cad);
    let sheet = dwg.d.sheet();
    sheet.items.iter().filter(|i| super::ui::is_table(&i.kind)).flat_map(|i| layout::pieces(&s, sheet, i)).any(|p| p.at.y - p.size().y < 0.0).then(|| "The table is longer than the sheet: choose it, then Split Table.".into())
}

/// The commands for the chosen table in the menu of the right button; `q` is
/// where that was pressed.
pub fn menu(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &Cad, q: Option<DVec2>) {
    let Some(id) = chosen(dwg) else { return };
    let row = q.and_then(|q| pieces(dwg, cad, id).iter().find_map(|p| p.row(q)));
    let item = |ui: &mut egui::Ui, t: &str| crate::icons::menu_item(ui, t).clicked();
    let mut done = false;
    ui.menu_button("       Split", |ui| {
        if let Some(r) = row {
            if item(ui, "Horizontally Above") {
                at_row(dwg, cad, id, r);
                done = true;
            }
            if item(ui, "Horizontally Below") {
                at_row(dwg, cad, id, r + 1);
                done = true;
            }
        }
        if item(ui, "Horizontal Auto Split...") {
            ask(dwg, cad, id);
            done = true;
        }
    });
    if is_split(dwg, id) {
        ui.menu_button("       Merge Table", |ui| {
            if item(ui, "Merge with Next") {
                merge_next(dwg, id);
                done = true;
            }
            if item(ui, "Merge All") {
                merge_all(dwg, id);
                done = true;
            }
        });
    }
    if movable(dwg, id) {
        ui.menu_button("       Move to Sheet", |ui| done |= sheets(ui, dwg, id));
    }
    if done {
        ui.close();
    }
    ui.separator();
}

/// Those of a view, and the revisions of a sheet, stay where they are.
fn movable(dwg: &Dwg, id: u32) -> bool {
    dwg.d.sheet().item(id).is_some_and(|i| !matches!(i.kind, Kind::HoleTable { .. } | Kind::RevisionTable))
}

fn sheets(ui: &mut egui::Ui, dwg: &mut Dwg, id: u32) -> bool {
    let mut to = None;
    for (n, s) in dwg.d.sheets.iter().enumerate().filter(|x| x.0 != dwg.d.active) {
        if ui.button(s.name.as_str()).clicked() {
            to = Some(n);
        }
    }
    if ui.button("New Sheet").clicked() {
        to = Some(sheet_like(dwg));
    }
    let Some(n) = to else { return false };
    let at = corner(&dwg.d.sheets[n]);
    to_sheet(dwg, id, n, at);
    dwg.d.active = n;
    dwg.sel = vec![Owner::Item(id)];
    dwg.fit = true;
    true
}

/// The same in the PropertyManager.
pub fn properties(ui: &mut egui::Ui, dwg: &mut Dwg, cad: &Cad, id: u32) {
    crate::ui::group_opt(ui, "Table", |ui| {
        if ui.button("Split Table...").on_hover_text("In several pieces, each with a head, that are moved by themselves. Right-click a row to split the table there.").clicked() {
            ask(dwg, cad, id);
        }
        if is_split(dwg, id) {
            ui.horizontal(|ui| {
                if ui.button("Merge with Next").clicked() {
                    merge_next(dwg, id);
                }
                if ui.button("Merge All").clicked() {
                    merge_all(dwg, id);
                }
            });
        }
        if movable(dwg, id) {
            ui.menu_button("Move to Sheet", |ui| {
                if sheets(ui, dwg, id) {
                    ui.close();
                }
            });
        }
    });
}

fn ask(dwg: &mut Dwg, cad: &Cad, id: u32) {
    let p = pieces(dwg, cad, id);
    let Some(a) = p.first() else { return };
    let (sheet, size) = (dwg.d.sheet(), a.size());
    let n: usize = p.iter().map(|p| p.rows.len() - 1).sum();
    let fits = room(sheet, a.at.y, (a.at.x, a.at.x + size.x), 2.0 * a.h);
    // (One that has its room is halved.)
    dwg.split = Some(Ask { item: id, most: if fits < n { fits } else { n.div_ceil(2).max(1) } as f64, keep: true, way: way_for(dwg, a) });
}

/// Horizontal Auto Split.
pub fn window(ctx: &egui::Context, dwg: &mut Dwg, cad: &mut Cad, _: &Kernel) {
    let Some(mut a) = dwg.split.take() else { return };
    if dwg.d.sheet().item(a.item).is_none() {
        return;
    }
    let n: usize = pieces(dwg, cad, a.item).iter().map(|p| p.rows.len() - 1).sum();
    let (mut open, mut ok, mut cancel) = (true, false, false);
    egui::Window::new("Horizontal Auto Split").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -40.0]).show(ctx, |ui| {
        ui.set_width(270.0);
        ui.horizontal(|ui| {
            ui.label("Maximum number of rows");
            ui.add(egui::DragValue::new(&mut a.most).range(1.0..=1000.0).speed(0.1).fixed_decimals(0));
        });
        ui.horizontal(|ui| {
            ui.label("Number of pieces:");
            ui.label(n.div_ceil(a.most.round().max(1.0) as usize).max(1).to_string());
        });
        ui.add_space(4.0);
        ui.label("Apply");
        ui.radio_value(&mut a.keep, false, "This time only");
        ui.radio_value(&mut a.keep, true, "Continuously").on_hover_text("When the table gets more rows, it is split further by itself.");
        ui.add_space(4.0);
        ui.label("Place new split table");
        for (w, t) in [(Way::Right, "To the Right"), (Way::Left, "To the Left"), (Way::Below, "Below")] {
            ui.radio_value(&mut a.way, w, t);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ok = ui.button("Apply").clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if ok {
        let ids = auto(dwg, cad, a.item, a.most.round().max(1.0) as usize, a.keep, a.way);
        dwg.sel = vec![Owner::Item(a.item)];
        let off = off_sheet(dwg, cad, &ids);
        if off > 0 {
            cad.set_status(format!("{off} pieces are off the sheet: right-click one, Move to Sheet."));
        }
    } else if open && !cancel {
        dwg.split = Some(a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::drawing::Drawing;

    fn long(n: usize) -> (Dwg, Cad, u32) {
        let mut dwg = Dwg::new(Drawing::new("t"));
        let rows = (0..=n).map(|r| vec![if r == 0 { "ITEM".into() } else { r.to_string() }, format!("PART-{r:04}"), "STEEL".into()]).collect();
        let at = corner(dwg.d.sheet());
        super::super::ui::add(&mut dwg, None, at, Kind::Table { rows, size: 2.975 });
        let id = chosen(&dwg).unwrap();
        (dwg, Cad::default(), id)
    }

    /// The items the pieces of all sheets list, in order; nothing leaves its
    /// sheet or lies on another piece.
    fn listed(dwg: &mut Dwg, cad: &Cad, on_sheet: bool) -> Vec<u32> {
        let mut out = vec![];
        for n in 0..dwg.d.sheets.len() {
            let s = source(dwg, cad);
            let sheet = &dwg.d.sheets[n];
            let all: Vec<Piece> = sheet.items.iter().flat_map(|i| layout::pieces(&s, sheet, i)).collect();
            out.extend(all.iter().flat_map(|p| {
                assert_eq!(p.rows[0][0], "ITEM");
                p.rows[1..].iter().map(|r| r[0].parse::<u32>().unwrap())
            }));
            let boxes = layout::table_boxes(&s, sheet);
            for (i, a) in boxes.iter().enumerate() {
                let size = sheet.paper.size();
                assert!(!on_sheet || a.0.min_element() > 0.0 && a.1.x < size.x && a.1.y < size.y, "{a:?} on {size}");
                assert!(!on_sheet || super::super::ui::block_box(sheet).is_none_or(|b| a.1.x <= b.0.x || a.0.y >= b.1.y), "on the title block");
                for b in &boxes[..i] {
                    assert!(a.0.x >= b.1.x || b.0.x >= a.1.x || a.0.y >= b.1.y || b.0.y >= a.1.y, "{a:?} on {b:?}");
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn a_long_table_goes_over_several_sheets() {
        let every: Vec<u32> = (1..=400).collect();
        let (mut dwg, cad, id) = long(400);
        assert!(too_long(&dwg, &cad).is_some());
        let more = over_sheets(&mut dwg, &cad, id);
        println!("{more:?}");
        assert!(!more.is_empty() && dwg.d.sheets.len() == more.len() + 1);
        assert_eq!(listed(&mut dwg, &cad, true), every);
        assert!(too_long(&dwg, &cad).is_none());
        // A sheet deleted: its rows are still listed.
        dwg.d.sheets.pop();
        assert_eq!(listed(&mut dwg, &cad, false), every);
        // It is kept in the file.
        let again: Drawing = serde_json::from_str(&serde_json::to_string(&dwg.d).unwrap()).unwrap();
        assert!(again == dwg.d);
        merge_all(&mut dwg, id);
        assert_eq!(dwg.d.sheets.iter().map(|s| s.items.len()).sum::<usize>(), 1);
        assert!(!is_split(&dwg, id));
        assert_eq!(listed(&mut dwg, &cad, false), every);
        // A short one stays as it is.
        let (mut dwg, cad, id) = long(5);
        assert!(over_sheets(&mut dwg, &cad, id).is_empty() && !is_split(&dwg, id));
    }

    /// At the right edge of the sheet the pieces go to the left.
    #[test]
    fn split_to_where_there_is_room() {
        let (mut dwg, cad, id) = long(20);
        assert_eq!(by_rows(&mut dwg, &cad, id, 10), (2, 0));
        let (mut dwg, cad, id) = long(20);
        let p = &pieces(&dwg, &cad, id)[0];
        let x = dwg.d.sheet().paper.size().x - 14.0 - p.size().x;
        dwg.d.sheet_mut().item_mut(id).unwrap().pos.x = x;
        assert_eq!(by_rows(&mut dwg, &cad, id, 10), (2, 0));
        let (_, second, _) = all(&dwg, id)[1];
        assert!(dwg.d.sheet().item(second).unwrap().pos.x < x);
        // So many that they have no room are told.
        let (mut dwg, cad, id) = long(200);
        assert!(by_rows(&mut dwg, &cad, id, 5).1 > 0);
    }

    #[test]
    fn split_at_a_row_and_merged() {
        let every: Vec<u32> = (1..=20).collect();
        let (mut dwg, cad, id) = long(20);
        // The row under the pointer: the eighth.
        let p = &pieces(&dwg, &cad, id)[0];
        let q = p.at + DVec2::new(5.0, -2.0 * p.h * 8.5);
        assert_eq!(p.row(q), Some(7));
        assert_eq!(p.row(p.at + DVec2::new(5.0, -1.0)), None);
        at_row(&mut dwg, &cad, id, 7);
        let parts = |dwg: &Dwg, cad: &Cad| -> Vec<(usize, usize)> { all(dwg, id).iter().map(|x| { let p = &pieces(dwg, cad, x.1)[0]; (p.first, p.rows.len() - 1) }).collect() };
        assert_eq!(parts(&dwg, &cad), [(0, 7), (7, 13)]);
        let second = all(&dwg, id)[1].1;
        at_row(&mut dwg, &cad, second, 12);
        assert_eq!(parts(&dwg, &cad), [(0, 7), (7, 5), (12, 8)]);
        // Neither at its first row nor past its last.
        at_row(&mut dwg, &cad, second, 7);
        at_row(&mut dwg, &cad, second, 12);
        assert_eq!(all(&dwg, id).len(), 3);
        assert_eq!(listed(&mut dwg, &cad, true), every);
        // The middle one deleted: its rows go back to the one before.
        dwg.sel = vec![Owner::Item(second)];
        super::super::ui::delete(&mut dwg);
        assert_eq!(parts(&dwg, &cad), [(0, 12), (12, 8)]);
        merge_next(&mut dwg, id);
        assert!(!is_split(&dwg, id));
        assert_eq!(listed(&mut dwg, &cad, true), every);
    }

    /// Continuously: more rows make another column by themselves; fewer, and
    /// a piece shows nothing.
    #[test]
    fn a_split_table_grows() {
        for (keep, way) in [(true, Way::Right), (true, Way::Below), (false, Way::Left)] {
            let (mut dwg, cad, id) = long(20);
            assert_eq!(auto(&mut dwg, &cad, id, 8, keep, way).len(), 3);
            for n in [45u32, 9, 20] {
                let rows: Vec<Vec<String>> = (0..=n).map(|r| vec![if r == 0 { "ITEM".into() } else { r.to_string() }]).collect();
                for i in &mut dwg.d.sheet_mut().items {
                    i.kind = Kind::Table { rows: rows.clone(), size: 2.975 };
                }
                assert_eq!(listed(&mut dwg, &cad, false), (1..=n).collect::<Vec<_>>());
                let s = source(&dwg, &cad);
                let longest = dwg.d.sheet().items.iter().flat_map(|i| layout::pieces(&s, dwg.d.sheet(), i)).map(|p| p.rows.len() - 1).max().unwrap();
                assert_eq!(longest as u32, if keep { 8 } else { (n.saturating_sub(16)).max(8) }, "{n} {keep}");
            }
        }
    }
}
