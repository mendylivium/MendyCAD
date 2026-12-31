//! Named groups of components ("Sector 1", "Drain"): shown, hidden,
//! selected, listed and drawn together, wherever they came from.

use bevy_egui::egui;

use super::{Asm, change, isolate};
use crate::state::{Cad, Sel};

/// Puts components in a group, or with no name out of theirs.
pub fn set(cad: &mut Cad, comps: &[u32], name: Option<&str>) {
    let name = name.map(str::trim).filter(|n| !n.is_empty()).map(String::from);
    change(cad, |asm| {
        for c in asm.a.comps.iter_mut().filter(|c| comps.contains(&c.id)) {
            c.group = name.clone();
        }
    });
}

pub fn hide(cad: &mut Cad, name: &str, on: bool) {
    change(cad, |asm| {
        let all = asm.a.members(name);
        asm.a.comps.iter_mut().filter(|c| all.contains(&c.id)).for_each(|c| c.hidden = on);
    });
}

/// All in it in one color.
pub fn color(cad: &mut Cad, name: &str, rgb: [f32; 3]) {
    change(cad, |asm| {
        let all = asm.a.members(name);
        asm.a.comps.iter_mut().filter(|c| all.contains(&c.id)).for_each(|c| c.look = Some(Box::new(crate::looks::plain(rgb))));
    });
}

pub fn only(cad: &mut Cad, name: &str) {
    let all = cad.asm.as_ref().map_or(vec![], |a| a.a.members(name));
    if !all.is_empty() {
        isolate(cad, &all);
    }
}

/// The right-click menu of a component: its group. `picked`: what is
/// selected with it.
pub fn menu(ui: &mut egui::Ui, cad: &mut Cad, comp: u32) -> bool {
    let Some(asm) = cad.asm.as_ref() else { return false };
    let picked = asm.print_picks(&cad.selection, comp);
    let all = asm.a.groups();
    let own = asm.a.comp(comp).and_then(|c| c.group.clone());
    let some_shown = own.as_ref().is_some_and(|n| asm.a.comps.iter().any(|c| c.group.as_ref() == Some(n) && !c.hidden));
    let mut done = false;
    let mut todo: Option<Box<dyn FnOnce(&mut Cad)>> = None;
    crate::ui::popup_submenu(ui, crate::icons::Icon::Folder, "Group", |ui| {
        let mut row = |ui: &mut egui::Ui, text: String, f: Box<dyn FnOnce(&mut Cad)>| {
            if crate::icons::menu_item(ui, &text).clicked() {
                todo = Some(f);
                done = true;
                ui.close();
            }
        };
        if let Some(n) = &own {
            ui.label(egui::RichText::new(n).weak());
            let (a, b, c) = (n.clone(), n.clone(), n.clone());
            row(ui, "Select Group".into(), Box::new(move |cad| {
                let all = cad.asm.as_ref().map_or(vec![], |x| x.a.members(&a));
                cad.selection = all.into_iter().map(Sel::Comp).collect();
            }));
            row(ui, if some_shown { "Hide Group" } else { "Show Group" }.into(), Box::new(move |cad| hide(cad, &b, some_shown)));
            row(ui, "Isolate Group".into(), Box::new(move |cad| only(cad, &c)));
            let p = picked.clone();
            row(ui, "Remove from Group".into(), Box::new(move |cad| set(cad, &p, None)));
            ui.separator();
        }
        for n in all.iter().filter(|n| Some(*n) != own.as_ref()) {
            let (n, p) = (n.clone(), picked.clone());
            row(ui, format!("Add to \"{n}\""), Box::new(move |cad| set(cad, &p, Some(&n))));
        }
        let p = picked.clone();
        row(ui, "New Group...".into(), Box::new(move |cad| {
            if let Some(a) = cad.asm.as_mut() {
                a.new_group = Some((p, String::new()));
            }
        }));
    });
    if let Some(f) = todo {
        f(cad);
    }
    done
}

/// New Group: its name.
pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some((comps, mut name)) = cad.asm.as_ref().and_then(|a: &Box<Asm>| a.new_group.clone()) else { return };
    let (mut open, mut ok, mut cancel) = (true, false, false);
    egui::Window::new("New Group").open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, -60.0]).show(ctx, |ui| {
        ui.set_width(280.0);
        ui.label(format!("A name for the {} selected.", if comps.len() == 1 { "component".to_string() } else { format!("{} components", comps.len()) }));
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY).hint_text("Sector 1"));
        if !r.has_focus() && !r.lost_focus() {
            r.request_focus();
        }
        ok |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ok |= ui.add_enabled(!name.trim().is_empty(), egui::Button::new("OK")).clicked();
            cancel |= ui.button("Cancel").clicked();
        });
    });
    cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let done = ok && !name.trim().is_empty();
    if let Some(a) = cad.asm.as_mut() {
        a.new_group = (open && !cancel && !done).then(|| (comps.clone(), name.clone()));
    }
    if done {
        set(cad, &comps, Some(&name));
    }
}
