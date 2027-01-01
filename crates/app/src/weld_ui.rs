//! The cut list of a weldment: its members grouped by profile and length,
//! as SolidWorks keeps it in the FeatureManager, and as a table.

use bevy_egui::egui::{self, RichText, vec2};
use mendy_document::FeatureKind;

use crate::icons::Icon;
use crate::state::{Cad, Sel};

/// One line of the cut list.
#[derive(Clone, Debug, PartialEq)]
pub struct CutItem {
    pub description: String,
    /// Of a member; 0 for plates and other bodies.
    pub length: f64,
    pub bodies: Vec<usize>,
}

impl CutItem {
    pub fn qty(&self) -> usize {
        self.bodies.len()
    }

    pub fn length_text(&self) -> String {
        if self.length > 0.0 { crate::units::len(self.length) } else { String::new() }
    }
}

/// The cut list of the part: empty when it has no structural members.
pub fn cut_list(cad: &Cad) -> Vec<CutItem> {
    cut_list_of(&cad.doc, &cad.out)
}

pub fn cut_list_of(doc: &mendy_document::Document, out: &mendy_kernel::BuildOutput) -> Vec<CutItem> {
    if out.members.is_empty() {
        return vec![];
    }
    let mut items: Vec<CutItem> = vec![];
    for (i, b) in out.bodies.iter().enumerate().filter(|(_, b)| !b.surface) {
        let pts: Vec<mendy_document::DVec3> = out.edges.iter().filter(|e| e.solid == i).flat_map(|e| e.points.iter().copied()).collect();
        // The member whose line the body lies on.
        let along = |m: &mendy_kernel::weld::Member| (b.center - m.frame.origin).cross(m.dir).length();
        let member = out.members.iter().filter(|m| along(m) < m.reach * 1.01).min_by(|a, c| along(a).total_cmp(&along(c)));
        // As long as its points reach along the line; and as much material
        // as so long a piece of the profile has (a plate on its line has more).
        let piece = member.and_then(|m| {
            let t: Vec<f64> = pts.iter().map(|p| (*p - m.frame.origin).dot(m.dir)).collect();
            let (lo, hi) = t.iter().fold((f64::MAX, f64::MIN), |(a, c), x| (a.min(*x), c.max(*x)));
            let ratio = b.volume / (m.profile.area().ok()? * (hi - lo).max(1e-9));
            (hi > lo && (0.5..1.05).contains(&ratio)).then(|| (m.description.clone(), ((hi - lo) * 100.0).round() / 100.0))
        });
        let (description, length) = match piece {
            Some(x) => x,
            None => {
                let name = doc.get(b.feature).map_or("Plate".to_string(), |f| match &f.kind {
                    FeatureKind::Extra(e) => e.kind().label().to_string(),
                    _ => "Plate".to_string(),
                });
                (format!("{name} ({:.0} mm³)", b.volume), 0.0)
            }
        };
        match items.iter_mut().find(|x| x.description == description && (x.length - length).abs() < 0.05) {
            Some(x) => x.bodies.push(i),
            None => items.push(CutItem { description, length, bodies: vec![i] }),
        }
    }
    items
}

/// The Cut list folder of the FeatureManager.
pub fn tree(ui: &mut egui::Ui, cad: &mut Cad) {
    // (Not before the first member the AI makes is shown.)
    let member = |f: &&mendy_document::Feature| matches!(f.kind, mendy_document::FeatureKind::Extra(mendy_document::extra::Extra::Member { .. }));
    if cad.ai.bodies.is_some() && cad.doc.features.iter().filter(member).all(|f| cad.ai.unseen.contains(&f.id)) {
        return;
    }
    let items = cut_list(cad);
    if items.is_empty() {
        return;
    }
    crate::ui::tree_row(ui, Icon::Folder, &format!("Cut list({})", items.len()), 14.0, false, false, false, false);
    for (n, it) in items.iter().enumerate() {
        let len = it.length_text();
        let text = if len.is_empty() { format!("{} ({})", it.description, it.qty()) } else { format!("{} <{}> ({})", it.description, len, it.qty()) };
        let on = it.bodies.iter().all(|b| cad.is_selected(Sel::Body(*b)));
        let r = crate::ui::tree_row(ui, Icon::Member, &text, 30.0, on, false, false, false).on_hover_text(format!("Item {}: {} pieces", n + 1, it.qty()));
        if r.clicked() {
            cad.selection = it.bodies.iter().map(|b| Sel::Body(*b)).collect();
        }
    }
}

/// The Cut List window.
pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    if !cad.cut_list_open {
        return;
    }
    let items = cut_list(cad);
    let mut open = true;
    egui::Window::new("Cut List").default_pos(egui::pos2(420.0, 220.0)).open(&mut open).resizable(true).default_width(460.0).show(ctx, |ui| {
        if items.is_empty() {
            ui.label("There are no structural members. Make them with Weldments > Structural Member.");
            return;
        }
        egui::Grid::new("cut_list").striped(true).spacing(vec2(16.0, 4.0)).show(ui, |ui| {
            for h in ["ITEM NO.", "QTY.", "DESCRIPTION", "LENGTH"] {
                ui.label(RichText::new(h).strong());
            }
            ui.end_row();
            for (n, it) in items.iter().enumerate() {
                ui.label((n + 1).to_string());
                ui.label(it.qty().to_string());
                ui.label(&it.description);
                ui.label(it.length_text());
                ui.end_row();
            }
        });
        let total: f64 = items.iter().map(|i| i.length * i.qty() as f64).sum();
        ui.separator();
        ui.label(format!("Total length of members: {}", crate::units::len(total)));
    });
    if !open {
        cad.cut_list_open = false;
    }
}
