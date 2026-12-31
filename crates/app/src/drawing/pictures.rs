//! Pictures in the title block: a company's logo, from a PNG, JPEG or SVG
//! file, kept in the drawing and in saved sheet formats. And the sheet format
//! new drawings begin with.

use bevy_egui::egui;
use mendy_document::art::{self, Art};
use mendy_document::import::Blob;
use std::sync::{Arc, Mutex};

use super::*;

/// What a logo can be.
pub const EXTS: &[&str] = &["png", "jpg", "jpeg", "svg", "bmp", "tif", "tiff", "PNG", "JPG", "JPEG", "SVG", "BMP", "TIF", "TIFF"];

/// The most pixels of a side that are kept: 60 mm of them print at 800 dpi.
const MOST: usize = 2048;

/// A picture of the drawing, read once.
pub fn read(data: &Blob) -> Option<Arc<Art>> {
    static KNOWN: Mutex<Vec<(Blob, Option<Arc<Art>>)>> = Mutex::new(vec![]);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = known.iter().find(|k| k.0 == *data) {
        return k.1.clone();
    }
    let made = data.unpack().ok().and_then(|b| {
        if art::is_svg(&b) {
            return art::svg(&b).ok().map(|a| a.0);
        }
        let (rgba, px) = crate::home::decode(&b)?;
        Some(Art::Pixels(art::Pixels { px, rgba }))
    });
    let made = made.map(Arc::new);
    if known.len() > 40 {
        known.remove(0);
    }
    known.push((data.clone(), made.clone()));
    made
}

/// A picture file as it is kept, its size, and what in it was left out.
pub fn packed(bytes: &[u8]) -> Result<(Blob, DVec2, Vec<&'static str>), String> {
    if art::is_svg(bytes) {
        let (a, left) = art::svg(bytes)?;
        return Ok((Blob::pack(bytes), a.size(), left));
    }
    let (data, ratio) = crate::looks_ui::picture_upto(bytes, MOST)?;
    Ok((data, DVec2::new(ratio, 1.0), vec![]))
}

/// As large as fits, with its proportions.
fn fitted(own: DVec2, room: DVec2) -> DVec2 {
    let own = own.max(DVec2::splat(1e-6));
    (own * (room / own).min_element()).max(DVec2::splat(0.5))
}

/// A picture on the title block that is being edited: in the company's cell
/// of the standard one while that is free, else above the block.
pub fn add(dwg: &mut Dwg, name: &str, bytes: &[u8]) -> Result<String, String> {
    let (data, own, left) = packed(bytes)?;
    if !dwg.format {
        dwg.edit_format(true);
    }
    let before = dwg.d.clone();
    let image = dwg.d.add_picture(name, data);
    let s = dwg.d.sheet();
    let (m, paper) = (s.margin(), s.paper.size());
    let free = s.title.company.is_empty() && !s.format.iter().flatten().any(|i| matches!(i.kind, Kind::Picture { .. }));
    let cell = DVec2::new(76.0, 14.0);
    let corner = DVec2::new(paper.x - m - cell.x, m + 34.0);
    let (pos, size) = if free && corner.x > m {
        let size = fitted(own, cell - DVec2::splat(3.0));
        (corner + (cell - size) / 2.0, size)
    } else {
        let size = fitted(own, DVec2::new(50.0, 20.0));
        (DVec2::new(paper.x - m - size.x - 3.0, m + 51.0), size)
    };
    ui::add(dwg, None, pos, Kind::Picture { image, size });
    dwg.undo.push(before);
    dwg.redo.clear();
    dwg.dirty = true;
    dwg.laid = None;
    let note = if left.is_empty() { String::new() } else { format!(" Left out of it: {}.", left.join(", ")) };
    Ok(format!("{name} is on the title block. Drag it to move it, a corner to size it.{note}"))
}

/// The file that was asked for is here.
pub fn opened(cad: &mut Cad, f: platform::Opened) {
    let name = f.name.clone();
    let bytes = crate::picture_ui::bytes_of(f);
    let Some(mut dwg) = cad.drawing.take() else { return };
    let done = bytes.and_then(|b| add(&mut dwg, &name, &b));
    cad.drawing = Some(dwg);
    match done {
        Ok(t) => cad.set_status(t),
        Err(e) => {
            cad.set_status(format!("{name}: {e}"));
            cad.notice = Some(crate::import_ui::Notice { title: "Picture".into(), text: format!("{name} could not be put on the title block.\n\n{e}"), convert: None });
        }
    }
}

/// The picture of a sheet on the screen.
pub fn draw(p: &egui::Painter, r: egui::Rect, art: &Arc<Art>) {
    let dots = p.ctx().pixels_per_point();
    let own = art.size();
    // A step finer than it is seen; steps of two, so that zooming does not
    // make a new one every time.
    let fine = |x: f32| (((x * dots).max(1.0) as usize).next_power_of_two()).min(MOST);
    let w = fine(r.width().max(r.height()));
    let w = if let Art::Pixels(_) = **art { w.min(own.max_element() as usize) } else { w };
    let k = w as f64 / own.max_element().max(1e-9);
    let (w, h) = (((own.x * k).round() as usize).max(1), ((own.y * k).round() as usize).max(1));
    let id = egui::Id::new(("sheet_picture", Arc::as_ptr(art) as usize));
    let old: Option<([usize; 2], egui::TextureHandle)> = p.ctx().data(|d| d.get_temp(id));
    let t = match old {
        Some((size, t)) if size == [w, h] => t,
        _ => {
            let x = art.pixels(w, h);
            let t = p.ctx().load_texture("sheet_picture", egui::ColorImage::from_rgba_unmultiplied(x.px, &x.rgba), egui::TextureOptions::LINEAR);
            p.ctx().data_mut(|d| d.insert_temp(id, ([w, h], t.clone())));
            t
        }
    };
    p.image(t.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
}

// ---------------------------------------------------------------------
// The sheet format of new drawings
// ---------------------------------------------------------------------

fn place() -> Option<PathBuf> {
    // (Tests must not depend on what the user has.)
    if cfg!(test) {
        return None;
    }
    Some(crate::recent::dir()?.join(format!("default.{FORMAT_EXT}")))
}

/// Is there one, and can there be one here?
pub fn has_default() -> Option<bool> {
    Some(place()?.exists())
}

/// New drawings begin with the title block of the sheet in front.
pub fn keep_default(d: &Drawing) -> Result<(), String> {
    let p = place().ok_or("There is no folder for settings here.")?;
    // What it says of this one drawing is not for others.
    let mut d = d.clone();
    let t = &mut d.sheet_mut().title;
    for v in [&mut t.title, &mut t.number, &mut t.revision, &mut t.date, &mut t.material, &mut t.finish] {
        v.clear();
    }
    platform::write_atomic(p, format_to_json(&d)).map_err(|e| e.to_string())
}

pub fn forget_default() {
    if let Some(p) = place() {
        let _ = std::fs::remove_file(p);
    }
}

/// The default title block on a new drawing, for its paper.
pub fn begin(d: &mut Drawing) {
    let Some(f) = place().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| format_from_json(&t).ok()) else { return };
    let paper = d.sheet().paper;
    d.take_format(f, Some(paper), false);
}
