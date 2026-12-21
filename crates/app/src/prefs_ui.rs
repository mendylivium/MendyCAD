//! Tools > Options: System Options and Document Properties.

use bevy_egui::egui::{self, Color32, RichText, Stroke, vec2};
use mendy_document::units::{Length, Mass, SYSTEMS, Units};

use crate::prefs::{self, Back, DEFAULT, Prefs, SCHEMES};
use crate::state::Cad;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Display,
    Colors,
    View,
    Sketch,
    Drawings,
    Import,
    Printing,
    Plugins,
    NewDocuments,
    Ai,
    // ---- document ----
    Units,
    Appearance,
}

const SYSTEM: [(Page, &str); 11] = [
    (Page::General, "General"),
    (Page::Display, "Display"),
    (Page::Colors, "Colors"),
    (Page::View, "View"),
    (Page::Sketch, "Sketch"),
    (Page::Drawings, "Drawings"),
    (Page::Import, "Import"),
    (Page::Printing, "3D Printing"),
    (Page::Plugins, "Plugins"),
    (Page::NewDocuments, "Default Units"),
    (Page::Ai, "AI"),
];
const DOCUMENT: [(Page, &str); 2] = [(Page::Units, "Units"), (Page::Appearance, "Appearance")];

/// What is changed in the window, until OK.
#[derive(Clone, Debug)]
pub struct Draft {
    pub page: Page,
    p: Prefs,
    before: Prefs,
    units: Units,
    color: [f32; 3],
    /// The plugin's theme chosen, when theme is 2.
    custom: String,
}

pub fn open(cad: &mut Cad, page: Page) {
    let mut p = prefs::get();
    p.reverse_wheel = cad.reverse_wheel;
    cad.options = Some(Box::new(Draft { page, p, before: p, units: cad.units(), color: cad.doc.color, custom: crate::theme::chosen() }));
}

pub fn window(ctx: &egui::Context, cad: &mut Cad) {
    let Some(mut d) = cad.options.take() else { return };
    let (mut shown, mut ok, mut cancel) = (true, false, false);
    let in_doc = DOCUMENT.iter().any(|x| x.0 == d.page);
    let name = SYSTEM.iter().chain(&DOCUMENT).find(|x| x.0 == d.page).map_or("", |x| x.1);
    let title = if in_doc { format!("Document Properties - {name}") } else { format!("System Options - {name}") };
    let h = (ctx.content_rect().height() - 330.0).clamp(240.0, 430.0);
    egui::Window::new(title).id(egui::Id::new("options")).default_pos(egui::pos2(300.0, 206.0)).open(&mut shown).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.set_width(640.0);
        ui.horizontal(|ui| {
            if ui.selectable_label(!in_doc, "  System Options  ").clicked() && in_doc {
                d.page = Page::General;
            }
            let doc = ui.add_enabled(!cad.home, egui::Button::selectable(in_doc, "  Document Properties  "));
            if doc.on_disabled_hover_text("No document is open").clicked() && !in_doc {
                d.page = Page::Units;
            }
        });
        ui.separator();
        ui.allocate_ui_with_layout(vec2(640.0, h), egui::Layout::left_to_right(egui::Align::Min), |ui| {
            ui.set_max_height(h);
            ui.allocate_ui_with_layout(vec2(150.0, h), egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                ui.set_min_height(h);
                for (p, t) in if in_doc { &DOCUMENT[..] } else { &SYSTEM[..] } {
                    // Neither prints nor runs plugins in the browser.
                    if crate::platform::WEB && matches!(p, Page::Printing | Page::Plugins) {
                        continue;
                    }
                    if ui.selectable_label(d.page == *p, *t).clicked() {
                        d.page = *p;
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt("options_page").max_height(h).min_scrolled_height(h).auto_shrink([false, false]).show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 12.0);
                    page(ui, cad, &mut d);
                });
            });
        });
        ui.separator();
        ui.horizontal(|ui| {
            if !in_doc && !matches!(d.page, Page::Ai | Page::Plugins) && ui.button("Reset...").on_hover_text("This page as it was when Mendy CAD was new").clicked() {
                reset(&mut d);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                cancel = ui.add(egui::Button::new("Cancel").min_size(vec2(80.0, 25.0))).clicked();
                ok = ui.add(egui::Button::new("OK").min_size(vec2(80.0, 25.0))).clicked();
            });
        });
    });
    let free = ctx.memory(|m| m.focused().is_none());
    cancel |= free && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if ok {
        finish(cad, &d);
    } else if shown && !cancel {
        cad.options = Some(d);
    }
}

/// OK.
pub fn finish(cad: &mut Cad, d: &Draft) {
    if d.p.theme == 2 {
        crate::theme::choose(&d.custom);
    }
    if let Err(e) = prefs::set(d.p) {
        cad.set_status(format!("The options could not be saved: {e}"));
    }
    let (p, b) = (&d.p, &d.before);
    // For what is open, too; but only what was changed here.
    if p.style != b.style {
        cad.display = p.display();
    }
    if p.perspective != b.perspective {
        cad.perspective = p.perspective;
    }
    if p.planes != b.planes {
        cad.show_planes = p.planes;
    }
    if p.relations != b.relations {
        cad.show_relations = p.relations;
    }
    cad.reverse_wheel = p.reverse_wheel;
    if !cad.home {
        cad.set_units(d.units);
        if d.color != cad.doc.color && !cad.in_assembly() {
            cad.checkpoint();
            cad.doc.color = d.color;
        }
    }
}

fn reset(d: &mut Draft) {
    let (p, n) = (&mut d.p, DEFAULT);
    match d.page {
        Page::General => {
            p.recent = n.recent;
            p.tablet = n.tablet;
            p.kernel = n.kernel;
            if p.theme != n.theme {
                p.theme = n.theme;
                prefs::follow_theme(p, "");
            }
        }
        Page::Display => {
            (p.style, p.perspective, p.planes, p.relations, p.triad, p.origin, p.antialias, p.edge_width, p.sketch_width, p.brightness, p.shine, p.quality) = (n.style, n.perspective, n.planes, n.relations, n.triad, n.origin, n.antialias, n.edge_width, n.sketch_width, n.brightness, n.shine, n.quality);
            (p.floor_grid, p.view_cube) = (n.floor_grid, n.view_cube);
            (p.profile, p.max_fps, p.light_moving, p.cache) = (n.profile, n.max_fps, n.light_moving, n.cache);
        }
        Page::Colors => (p.back, p.top, p.bottom, p.edge, p.select, p.hover, p.under, p.fully, p.over, p.dims, p.part) = (n.back, n.top, n.bottom, n.edge, n.select, n.hover, n.under, n.fully, n.over, n.dims, n.part),
        Page::View => (p.reverse_wheel, p.zoom_to_cursor, p.zoom_speed, p.rotate_speed, p.transition) = (n.reverse_wheel, n.zoom_to_cursor, n.zoom_speed, n.rotate_speed, n.transition),
        Page::Sketch => (p.auto_relations, p.snap, p.normal_to, p.input_value, p.numeric_input, p.numeric_dims) = (n.auto_relations, n.snap, n.normal_to, n.input_value, n.numeric_input, n.numeric_dims),
        Page::Drawings => (p.third_angle, p.paper, p.text) = (n.third_angle, n.paper, n.text),
        Page::NewDocuments => p.units = n.units,
        Page::Import => (p.mesh_fit, p.mesh_tol) = (n.mesh_fit, n.mesh_tol),
        _ => {}
    }
}

/// The performance profile, and what it sets. Changing one of its settings
/// makes it Custom, starting from what the profile had.
fn performance(ui: &mut egui::Ui, p: &mut Prefs) {
    use crate::perf::{self, PROFILES};
    ui.horizontal(|ui| {
        ui.label("Profile");
        let was = p.profile;
        egui::ComboBox::from_id_salt("perf_profile").width(140.0).selected_text(PROFILES[p.profile.min(4) as usize]).show_ui(ui, |ui| {
            for (i, n) in PROFILES.iter().enumerate() {
                ui.selectable_value(&mut p.profile, i as u8, *n);
            }
        });
        if p.profile == perf::CUSTOM && was != perf::CUSTOM {
            let t = perf::tuning(&Prefs { profile: was, ..*p });
            (p.antialias, p.quality, p.max_fps, p.light_moving, p.cache) = (t.antialias, t.quality, t.max_fps, t.light_moving, t.cache);
        }
    })
    .response
    .on_hover_text("Low-End for slow computers and integrated graphics; High Quality for a dedicated graphics card. Automatic chooses for this computer.");
    if p.profile == perf::AUTOMATIC {
        let why = perf::auto_reason();
        let chosen = PROFILES[perf::auto_level() as usize];
        note(ui, &if why.is_empty() { format!("Now: {chosen}.") } else { format!("Now: {chosen}, for {why}.") });
    }
    let t = perf::tuning(p);
    let mut v = t;
    ui.checkbox(&mut v.antialias, "Anti-aliasing (smooth edges)").on_hover_text("Off draws faster on slow graphics");
    let pick = |ui: &mut egui::Ui, label: &str, id: &str, value: &mut u8, names: &[(u8, &str)], tip: &str| {
        ui.horizontal(|ui| {
            ui.label(label);
            let now = names.iter().find(|x| x.0 == *value).map_or("", |x| x.1);
            egui::ComboBox::from_id_salt(id).width(170.0).selected_text(now).show_ui(ui, |ui| {
                for (k, n) in names {
                    ui.selectable_value(value, *k, *n);
                }
            });
        })
        .response
        .on_hover_text(tip);
    };
    pick(ui, "Image quality", "image_quality", &mut v.quality, &[(0, "Low (faster)"), (1, "Medium"), (2, "High (smoother curves)")], "How finely curved faces are shown. Lower builds and opens faster; the model itself is the same.");
    pick(ui, "Frame rate limit", "max_fps", &mut v.max_fps, &[(30, "30 a second"), (60, "60 a second"), (0, "As the screen")], "Fewer frames leave the processor and graphics more time, and a laptop cooler");
    pick(ui, "While the view turns", "light_moving", &mut v.light_moving, &[(0, "Draw everything"), (1, "No edges on large models"), (2, "No edges")], "Model edges left out while the view turns or zooms, back as soon as it stops");
    pick(ui, "Rebuild cache", "cache", &mut v.cache, &[(0, "Small (less memory)"), (1, "Normal"), (2, "Large (faster edits)")], "How many built steps are kept, so that an edit rebuilds from the nearest one");
    if v != t {
        p.profile = perf::CUSTOM;
        (p.antialias, p.quality, p.max_fps, p.light_moving, p.cache) = (v.antialias, v.quality, v.max_fps, v.light_moving, v.cache);
    }
}

fn head(ui: &mut egui::Ui, t: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(t).strong().color(Color32::from_rgb(0, 70, 140)));
}

fn note(ui: &mut egui::Ui, t: &str) {
    ui.add(egui::Label::new(RichText::new(t).weak()).wrap());
}

fn slider(ui: &mut egui::Ui, t: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(150.0, 20.0), egui::Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, t, egui::FontId::proportional(12.5), Color32::from_rgb(30, 32, 36));
        ui.spacing_mut().slider_width = 170.0;
        ui.add(egui::Slider::new(v, range).max_decimals(2));
    });
}

fn swatch(ui: &mut egui::Ui, t: &str, c: &mut [f32; 3]) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(220.0, 20.0), egui::Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, t, egui::FontId::proportional(12.5), Color32::from_rgb(30, 32, 36));
        // As they are on the screen; only a change is written back.
        let mut b = c.map(|v| (v * 255.0).round() as u8);
        let r = ui.color_edit_button_srgb(&mut b);
        if r.changed() {
            *c = b.map(|v| f32::from(v) / 255.0);
        }
        crate::theme::swatch(ui, &r, Color32::from_rgb(b[0], b[1], b[2]));
    });
}

fn units_page(ui: &mut egui::Ui, u: &mut Units) {
    head(ui, "Unit system");
    for (name, what, s) in SYSTEMS {
        if ui.radio(u.system() == name, format!("{name} ({what})")).clicked() {
            *u = s;
        }
    }
    let _ = ui.radio(u.system() == "Custom", "Custom: choose below");
    head(ui, "Units");
    egui::Grid::new("units_grid").num_columns(3).spacing([14.0, 6.0]).show(ui, |ui| {
        let places = |ui: &mut egui::Ui, v: &mut u8| {
            let mut n = *v;
            egui::ComboBox::from_id_salt(ui.next_auto_id()).width(110.0).selected_text(if n == 0 { "None".into() } else { format!(".{}", "12345678".chars().take(n as usize).collect::<String>()) }).show_ui(ui, |ui| {
                for k in 0..=8u8 {
                    ui.selectable_value(&mut n, k, if k == 0 { "None".to_string() } else { format!(".{}", "12345678".chars().take(k as usize).collect::<String>()) });
                }
            });
            *v = n;
        };
        ui.label(RichText::new("Type").weak());
        ui.label(RichText::new("Unit").weak());
        ui.label(RichText::new("Decimals").weak());
        ui.end_row();
        ui.label("Length");
        egui::ComboBox::from_id_salt("len_unit").width(130.0).selected_text(u.length.name()).show_ui(ui, |ui| {
            for l in Length::ALL {
                ui.selectable_value(&mut u.length, l, l.name());
            }
        });
        places(ui, &mut u.decimals);
        ui.end_row();
        ui.label("Angle");
        ui.label("degrees");
        places(ui, &mut u.angle_decimals);
        ui.end_row();
        ui.label("Mass");
        egui::ComboBox::from_id_salt("mass_unit").width(130.0).selected_text(u.mass.name()).show_ui(ui, |ui| {
            for m in Mass::ALL {
                ui.selectable_value(&mut u.mass, m, m.name());
            }
        });
        ui.end_row();
    });
    ui.add_space(6.0);
    note(ui, &format!("For example, 25.4 mm is shown as {} {}. The model does not change, only how it is shown and typed. You can always type another unit: 1in, 3/8\", 2.5cm.", u.len(25.4), u.length.symbol()));
    note(ui, "Equations calculate in millimeters.");
}

fn page(ui: &mut egui::Ui, cad: &mut Cad, d: &mut Draft) {
    let p = &mut d.p;
    match d.page {
        Page::General => {
            head(ui, "Color theme");
            let was = (p.theme, d.custom.clone());
            // Light and Dark, then the themes of plugins, by plugin.
            let themes = crate::plugins::themes::all();
            let now = match p.theme {
                0 => "Light".to_string(),
                1 => "Dark".to_string(),
                _ => themes.iter().find(|t| t.id == d.custom).map_or_else(|| "Light (its plugin is gone)".to_string(), |t| t.name.clone()),
            };
            ui.horizontal(|ui| {
                ui.label("Theme");
                egui::ComboBox::from_id_salt("theme").width(180.0).selected_text(now).show_ui(ui, |ui| {
                    ui.selectable_value(&mut p.theme, 0, "Light");
                    ui.selectable_value(&mut p.theme, 1, "Dark");
                    let mut last = String::new();
                    for t in &themes {
                        if t.plugin != last {
                            ui.separator();
                            ui.label(egui::RichText::new(&t.plugin).weak().size(11.0));
                            last = t.plugin.clone();
                        }
                        if ui.selectable_label(p.theme == 2 && d.custom == t.id, &t.name).clicked() {
                            p.theme = 2;
                            d.custom = t.id.clone();
                        }
                    }
                });
            });
            if (p.theme, d.custom.clone()) != was {
                prefs::follow_theme(p, &d.custom);
            }
            note(ui, "Dark is easier on the eyes in a dim room. The viewport background follows; it can be set apart on the Colors page. Plugins may bring themes of their own, listed after these.");
            head(ui, "Tablet mode");
            ui.horizontal(|ui| {
                ui.label("Tablet mode");
                let names = ["Auto", "On", "Off"];
                egui::ComboBox::from_id_salt("tablet").width(120.0).selected_text(names[p.tablet.min(2) as usize]).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut p.tablet, i as u8, *n);
                    }
                });
            });
            note(ui, "For fingers on a touch screen: bigger buttons, a touch toolbar and a number pad. While a sketch tool draws, the finger aims with a magnifier and clicks where it is lifted; a finger on a sketch point or line drags it. Two fingers move and zoom the view. A stylus works as a mouse. Auto turns it on in the browser of a tablet or phone.");
            if mendy_kernel::has_choice() {
                head(ui, "Modeling kernel");
                let names = ["OpenCASCADE (default)", "mendy-brep (experimental)"];
                egui::ComboBox::from_id_salt("modeling_kernel").width(220.0).selected_text(names[p.kernel.min(1) as usize]).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut p.kernel, i as u8, *n);
                    }
                });
                note(ui, "What computes the solids. mendy-brep is our own kernel, still being worked on: it is often faster, but some shapes can come out wrong. A part that it cannot build is built by OpenCASCADE instead. Files are the same with both, so you can change back at any time. Evaluate > Performance Evaluation tells which one built a part.");
            }
            head(ui, "Start page");
            ui.horizontal(|ui| {
                ui.label("Recent documents to show");
                ui.add(egui::DragValue::new(&mut p.recent).update_while_editing(false).range(5..=100));
            });
            head(ui, "Files");
            note(ui, "File > Open reads Mendy CAD documents, STEP, BREP, STL, OBJ, 3MF and DXF, and DWG where a converter is installed.");
            if let Some(dir) = crate::recent::dir() {
                note(ui, &format!("Settings are kept in {}", dir.display()));
            }
        }
        Page::Display => {
            head(ui, "Display style");
            for (i, t) in [(0, "Shaded With Edges"), (1, "Shaded"), (4, "Hidden Lines Removed"), (3, "Hidden Lines Visible"), (2, "Wireframe")] {
                ui.radio_value(&mut p.style, i, t);
            }
            ui.checkbox(&mut p.perspective, "Perspective");
            head(ui, "Show");
            ui.checkbox(&mut p.planes, "Planes");
            ui.checkbox(&mut p.relations, "Sketch relations");
            ui.checkbox(&mut p.origin, "Origin");
            ui.checkbox(&mut p.triad, "Reference triad");
            ui.checkbox(&mut p.floor_grid, "Floor grid").on_hover_text("A grid on the plane of the sketch being drawn, or of the last one; with no sketch yet, the Front Plane (XY)");
            ui.checkbox(&mut p.view_cube, "View cube").on_hover_text("A cube with the axes in the lower left of the view, in place of the triad; click a face to look at it");
            head(ui, "Performance");
            performance(ui, p);
            head(ui, "Graphics");
            slider(ui, "Edge width", &mut p.edge_width, 0.5..=5.0);
            slider(ui, "Sketch line width", &mut p.sketch_width, 0.5..=6.0);
            slider(ui, "Brightness", &mut p.brightness, 0.3..=2.0);
            slider(ui, "Shininess", &mut p.shine, 0.0..=1.0);
        }
        Page::Colors => {
            head(ui, "Scheme");
            let now = SCHEMES.iter().find(|s| (s.1, s.2, s.3, s.4, s.5) == (p.back, p.top, p.bottom, p.edge, p.under)).map_or("Custom", |s| s.0);
            egui::ComboBox::from_id_salt("scheme").width(220.0).selected_text(now).show_ui(ui, |ui| {
                for s in SCHEMES {
                    if ui.selectable_label(now == s.0, s.0).clicked() {
                        (p.back, p.top, p.bottom, p.edge, p.under) = (s.1, s.2, s.3, s.4, s.5);
                        p.fully = if s.0 == "Dark" { [1.0; 3] } else { DEFAULT.fully };
                    }
                }
            });
            // What it will look like.
            let (r, _) = ui.allocate_exact_size(vec2(220.0, 74.0), egui::Sense::hover());
            let c = |c: [f32; 3]| Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
            let (top, low) = (c(p.top), c(if p.back == Back::Plain { p.top } else { p.bottom }));
            let mut m = egui::Mesh::default();
            for (q, k) in [(r.left_top(), top), (r.right_top(), top), (r.right_bottom(), low), (r.left_bottom(), low)] {
                m.colored_vertex(q, k);
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            // In its true colors, in either theme.
            let kp = crate::theme::keep(ui.painter(), r);
            kp.add(m);
            let b = |x: f32, color: [f32; 3]| {
                let q = egui::Rect::from_center_size(egui::pos2(r.left() + x, r.center().y), vec2(40.0, 40.0));
                kp.rect(q, 1.0, c(color), Stroke::new(1.5, c(p.edge)), egui::StrokeKind::Inside);
            };
            b(36.0, p.part);
            b(86.0, p.select);
            b(136.0, p.hover);
            for (i, k) in [p.under, p.fully, p.over].into_iter().enumerate() {
                let y = r.top() + 20.0 + 17.0 * i as f32;
                kp.hline(r.left() + 168.0..=r.left() + 210.0, y, Stroke::new(2.0, c(k)));
            }
            head(ui, "Viewport");
            ui.horizontal(|ui| {
                ui.radio_value(&mut p.back, Back::Gradient, "Gradient");
                ui.radio_value(&mut p.back, Back::Plain, "Plain");
            });
            swatch(ui, if p.back == Back::Plain { "Background" } else { "Top gradient color" }, &mut p.top);
            if p.back == Back::Gradient {
                swatch(ui, "Bottom gradient color", &mut p.bottom);
            }
            swatch(ui, "Model edges", &mut p.edge);
            head(ui, "Selection");
            swatch(ui, "Selected item", &mut p.select);
            swatch(ui, "Highlight", &mut p.hover);
            head(ui, "Sketch");
            swatch(ui, "Under defined", &mut p.under);
            swatch(ui, "Fully defined", &mut p.fully);
            swatch(ui, "Over defined", &mut p.over);
            swatch(ui, "Dimensions", &mut p.dims);
            head(ui, "New parts");
            swatch(ui, "Color", &mut p.part);
        }
        Page::View => {
            head(ui, "Mouse");
            ui.checkbox(&mut p.reverse_wheel, "Reverse direction of mouse wheel zoom");
            ui.checkbox(&mut p.zoom_to_cursor, "Zoom about the cursor");
            slider(ui, "Zoom speed", &mut p.zoom_speed, 0.2..=4.0);
            slider(ui, "Rotation speed", &mut p.rotate_speed, 0.2..=4.0);
            head(ui, "Transitions");
            slider(ui, "View transition (seconds)", &mut p.transition, 0.0..=2.0);
            note(ui, "0 switches views at once.");
        }
        Page::Sketch => {
            head(ui, "Sketch");
            ui.checkbox(&mut p.normal_to, "Auto-rotate view normal to the sketch plane");
            ui.checkbox(&mut p.input_value, "Input dimension value");
            ui.checkbox(&mut p.numeric_input, "Enable on screen numeric input on entity creation");
            ui.add_enabled_ui(p.numeric_input, |ui| {
                ui.indent("numeric_dims", |ui| ui.checkbox(&mut p.numeric_dims, "Create dimension only when value is entered"));
            });
            ui.checkbox(&mut p.relations, "Display relations");
            head(ui, "Relations/Snaps");
            ui.checkbox(&mut p.snap, "Enable snapping");
            ui.checkbox(&mut p.auto_relations, "Automatic relations");
        }
        Page::Drawings => {
            head(ui, "New drawings");
            ui.horizontal(|ui| {
                ui.label("Type of projection");
                ui.radio_value(&mut p.third_angle, true, "Third angle");
                ui.radio_value(&mut p.third_angle, false, "First angle");
            });
            ui.horizontal(|ui| {
                ui.label("Sheet size");
                let all = mendy_document::drawing::Paper::ALL;
                let i = (p.paper as usize).min(all.len() - 1);
                egui::ComboBox::from_id_salt("paper").width(180.0).selected_text(all[i].label()).show_ui(ui, |ui| {
                    for (k, x) in all.iter().enumerate() {
                        ui.selectable_value(&mut p.paper, k as u8, x.label());
                    }
                });
            });
            ui.horizontal(|ui| {
                ui.label("Text height");
                ui.add(egui::DragValue::new(&mut p.text).update_while_editing(false).range(0.5..=20.0).speed(0.05).suffix(" mm"));
            });
            note(ui, "Dimensions are in the units of the part.");
        }
        Page::NewDocuments => {
            note(ui, "For new parts and assemblies. Those of the open document are in Document Properties.");
            units_page(ui, &mut p.units);
        }
        Page::Import => {
            head(ui, "Mesh files (STL, OBJ, 3MF)");
            ui.checkbox(&mut p.mesh_fit, "Recognize surfaces (planes, cylinders, cones, spheres, tori)").on_hover_text("As Tools > Convert Mesh: the body gets real round faces instead of many flat triangles. Slower to open.");
            ui.add_enabled_ui(p.mesh_fit, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Tolerance");
                    ui.add(egui::DragValue::new(&mut p.mesh_tol).update_while_editing(false).range(0.001..=5.0).speed(0.005).suffix(" mm"));
                });
            });
            note(ui, "Without it, each triangle is a flat face. A body that cannot be recognized (open, or not one solid) is opened as triangles.");
        }
        Page::Printing => {
            head(ui, "3D Printing");
            crate::print::ui::options_page(ui);
        }
        Page::Plugins => {
            head(ui, "Plugins");
            crate::plugins::options_page(ui);
        }
        Page::Ai => {
            head(ui, "AI");
            if crate::platform::WEB {
                note(ui, "Not in the browser.");
            } else {
                if ui.button("AI Assistant and API keys...").clicked() {
                    cad.ai_settings = true;
                }
                if ui.button("AI Access (MCP)...").clicked() {
                    cad.mcp_open = true;
                }
            }
        }
        Page::Units => units_page(ui, &mut d.units),
        Page::Appearance => {
            head(ui, "Appearance");
            if cad.in_assembly() {
                note(ui, "An assembly has the colors of its parts.");
            } else {
                swatch(ui, "Color of the part", &mut d.color);
            }
        }
    }
}
