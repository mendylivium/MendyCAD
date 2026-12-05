//! What is sent along with a message: comments on parts of the model, and files.

use bevy::math::{DVec3, Vec2};
use bevy_egui::egui::{self, Color32, FontId, RichText, Stroke, vec2};
use serde_json::{Value, json};

use super::{api, chat};
use crate::mcp;
use crate::state::{AiComment, Cad};
use crate::view::ViewInfo;

const RED: Color32 = Color32::from_rgb(214, 48, 49);
/// Bytes of a picture that every provider takes.
const MOST_PICTURE: usize = 3_500_000;
const MOST_TEXT: usize = 200_000;
const MOST: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// What the user sees of it.
    pub title: String,
    /// What the AI reads.
    pub text: String,
    /// Kind and content, as text.
    pub image: Option<(String, String)>,
    /// Where it is in the model, in which document, and its number.
    pub pin: Option<(DVec3, String)>,
    pub number: usize,
    /// A file given to a coding agent by its path, which it reads itself.
    pub path: Option<std::path::PathBuf>,
}

/// A message of the user.
pub(super) fn message(kind: api::Kind, text: &str, with: &[Attachment], pictures: bool) -> Value {
    if with.is_empty() {
        return json!({ "role": "user", "content": text });
    }
    let mut parts = vec![];
    for a in with {
        let no = if a.image.is_some() && !pictures { " (There is a picture, but you cannot see pictures.)" } else { "" };
        parts.push(json!({ "type": "text", "text": format!("{}{no}", a.text) }));
        if let Some((mime, data)) = a.image.as_ref().filter(|_| pictures) {
            parts.push(match kind {
                api::Kind::Claude => json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } }),
                api::Kind::OpenAi => json!({ "type": "image_url", "image_url": { "url": format!("data:{mime};base64,{data}") } }),
            });
        }
    }
    parts.push(json!({ "type": "text", "text": if text.is_empty() { "Please do what the comments say." } else { text } }));
    json!({ "role": "user", "content": parts })
}

/// Begin a comment on what is under the cursor, or on all that is selected if
/// that is a part of it.
pub fn start(cad: &mut Cad, vi: &ViewInfo, at: Vec2, hit: Option<crate::state::Sel>) {
    let on = match hit {
        Some(h) if cad.selection.contains(&h) => cad.selection.clone(),
        Some(h) => vec![h],
        None => cad.selection.clone(),
    };
    let point = place(cad, vi, at, &on);
    cad.ai_comment = Some(AiComment { on, point, sheet: None, text: String::new(), pick: false, at, fresh: true });
}

/// The same, for a row of a tree.
pub fn start_on(cad: &mut Cad, s: crate::state::Sel, at: Vec2) {
    let on = if cad.selection.contains(&s) { cad.selection.clone() } else { vec![s] };
    let point = own_place(cad, &on);
    cad.ai_comment = Some(AiComment { on, point, sheet: None, text: String::new(), pick: false, at, fresh: true });
}

/// On a drawing.
pub fn start_sheet(cad: &mut Cad, q: bevy::math::DVec2, title: String, page: mendy_document::plot::Page, at: Vec2) {
    cad.ai_comment = Some(AiComment { on: vec![], point: None, sheet: Some((q, title, page)), text: String::new(), pick: false, at, fresh: true });
}

fn place(cad: &Cad, vi: &ViewInfo, at: Vec2, on: &[crate::state::Sel]) -> Option<DVec3> {
    use crate::state::Sel;
    if vi.viewport.contains(at) {
        if let Some((f, t)) = crate::view::pick_face(cad, vi, at) {
            let edge = on.iter().any(|s| matches!(s, Sel::Edge(_) | Sel::Feature(_) | Sel::Comp(_) | Sel::Body(_)));
            if on.contains(&Sel::Face(f)) || edge {
                let (o, d) = vi.ray(at);
                return Some((o + d * t).as_dvec3());
            }
        }
        if let Some(q) = cad.sketch.as_ref().and_then(|s| Some(s.frame.to_world(vi.on_frame(at, &s.frame)?))) {
            return Some(q);
        }
    }
    own_place(cad, on)
}

fn own_place(cad: &Cad, on: &[crate::state::Sel]) -> Option<DVec3> {
    use crate::state::Sel;
    let body = |i: usize| cad.out.bodies.get(i).map(|b| b.center);
    on.iter().find_map(|s| match s {
        Sel::Face(i) => cad.out.faces.get(*i).map(|f| f.center),
        Sel::Edge(i) => cad.out.edges.get(*i).map(|e| e.edge_ref().mid),
        Sel::Body(i) => body(*i),
        Sel::Comp(c) => cad.asm.as_ref().and_then(|a| a.bodies_of(*c).find_map(body)),
        _ => None,
    })
}

/// The small window to write a comment in.
pub fn window(ctx: &egui::Context, cad: &mut Cad, vi: &ViewInfo) {
    let Some(mut c) = cad.ai_comment.take() else { return };
    if c.pick {
        let hit = crate::view::pick_part(cad, vi, c.at, false);
        let on = std::mem::take(&mut c.on);
        start(cad, vi, c.at, hit);
        if let Some(new) = cad.ai_comment.take() {
            c = new;
        }
        // Of a face of it, the component is named, too.
        for s in on {
            if !c.on.contains(&s) {
                c.on.push(s);
            }
        }
    }
    let title = match &c.sheet {
        Some((_, t, _)) => t.clone(),
        None => title(cad, &c),
    };
    let (mut ok, mut cancel) = (false, false);
    let screen = ctx.content_rect();
    let pos = egui::pos2((c.at.x + 12.0).min(screen.right() - 330.0).max(8.0), (c.at.y + 8.0).min(screen.bottom() - 190.0).max(40.0));
    let mut open = true;
    egui::Window::new("Comment for the AI").id(egui::Id::new("ai_comment")).default_pos(pos).open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
        ui.set_width(300.0);
        ui.add(egui::Label::new(RichText::new(title.as_str()).strong()).truncate());
        let id = egui::Id::new("ai_comment_text");
        if ui.memory(|m| m.has_focus(id)) {
            ok = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        }
        cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let r = ui.add(egui::TextEdit::multiline(&mut c.text).id(id).hint_text("What should be different here?").desired_rows(3).desired_width(f32::INFINITY));
        if std::mem::take(&mut c.fresh) {
            r.request_focus();
        }
        ui.horizontal(|ui| {
            ok |= ui.add(egui::Button::new("OK").min_size(vec2(76.0, 24.0))).clicked();
            cancel |= ui.add(egui::Button::new("Cancel").min_size(vec2(76.0, 24.0))).clicked();
            ui.label(RichText::new("It is added to the chat.").weak());
        });
    });
    if ok && !c.text.trim().is_empty() {
        attach(cad, vi, c, title);
        cad.ai_open = true;
        cad.ai_focus = true;
    } else if open && !cancel {
        cad.ai_comment = Some(c);
    }
}

fn title(cad: &Cad, c: &AiComment) -> String {
    let names: Vec<String> = c.on.iter().map(|s| mcp::describe(cad, s).0).collect();
    match names.len() {
        0 => cad.doc.name.clone(),
        1..=3 => names.join(", "),
        n => format!("{}, {} and {} more", names[0], names[1], n - 2),
    }
}

pub(super) fn attach(cad: &mut Cad, vi: &ViewInfo, c: AiComment, title: String) {
    let number = {
        let mut c = chat();
        if c.attached.len() >= MOST {
            c.items.push(super::Item::Error("That is enough for one message: send it first.".into()));
            return;
        }
        c.number += 1;
        c.number
    };
    let image = match &c.sheet {
        Some((q, _, page)) => Some(mcp::png_of(900, 640, &crate::recent::sheet_marked(page, 900, 640, Some((*q, number))))),
        None if cad.out.faces.is_empty() => None,
        None => Some(mcp::png_of(800, 600, &crate::recent::marked(cad, vi.rot, 800, 600, &c.on, c.point.map(|p| (p, number))))),
    };
    let on: Vec<Value> = c.on.iter().map(|s| mcp::describe(cad, s).1).collect();
    let mut about = json!({ "document": cad.doc.name, "on": on });
    if let Some(p) = c.point {
        about["clicked_at"] = json!([p.x, p.y, p.z].map(|v| (v * 1000.0).round() / 1000.0));
    }
    if let Some((q, t, _)) = &c.sheet {
        about = json!({ "drawing_of": cad.doc.name, "on": t, "sheet_position_mm": [q.x, q.y] });
    }
    let seen = if image.is_some() { " The picture shows the place, marked red with that number." } else { "" };
    let text = format!("Comment {number} of the user, on {about}. Indices are those of when it was written; if the model has changed since, find the place by its geometry.{seen}\nThe comment: {}", c.text.trim());
    let pin = c.point.map(|p| (p, cad.doc.name.clone()));
    let short: String = c.text.trim().replace('\n', " ");
    chat().attached.push(Attachment { title: format!("{title}: {short}"), text, image, pin, number, path: None });
}

/// Numbered pins where the comments are that were not sent yet.
pub fn pins(painter: &egui::Painter, cad: &Cad, vi: &ViewInfo) {
    let draft = cad.ai_comment.as_ref().and_then(|c| c.point).map(|p| (p, String::from("?")));
    let list: Vec<(DVec3, String)> = {
        let c = chat();
        c.attached.iter().filter_map(|a| a.pin.as_ref().filter(|p| p.1 == cad.doc.name).map(|p| (p.0, a.number.to_string()))).collect()
    };
    for (p, t) in list.into_iter().chain(draft) {
        let s = vi.to_screen_d(p);
        let tip = egui::pos2(s.x, s.y);
        let c = tip + vec2(0.0, -20.0);
        painter.add(egui::Shape::convex_polygon(vec![tip, c + vec2(-6.0, 5.0), c + vec2(6.0, 5.0)], RED, Stroke::NONE));
        painter.circle(c, 11.0, RED, Stroke::new(1.5, Color32::WHITE));
        painter.text(c, egui::Align2::CENTER_CENTER, t, FontId::proportional(12.5), Color32::WHITE);
    }
}

/// Attach files of any kind for a coding agent: it gets each one's name, size
/// and path, and reads it with its own read tool, which may read only these
/// (as SolidCraft does). Pictures go along as pictures too.
pub fn pick_by_path() {
    let Some(paths) = rfd::FileDialog::new().pick_files() else { return };
    let mut c = chat();
    for p in paths.into_iter().take(200) {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let size = std::fs::metadata(&p).map_or(0, |m| m.len());
        let picture = ["png", "jpg", "jpeg", "gif", "webp"].iter().any(|e| name.to_lowercase().ends_with(&format!(".{e}")));
        let image = if picture && size <= 40 << 20 { std::fs::read(&p).ok().and_then(|b| file(&name, b).ok()).and_then(|a| a.image) } else { None };
        let text = format!("A file the user attached by path: {} ({} bytes). Read it with your read tool if you need what is in it.", p.display(), size);
        c.attached.push(Attachment { title: name, text, image, pin: None, number: 0, path: Some(p) });
    }
}

/// Attach a file of the user's.
pub fn pick_file() {
    let Some(paths) = rfd::FileDialog::new().add_filter("Pictures and text", &["png", "jpg", "jpeg", "webp", "gif", "txt", "csv", "md"]).pick_files() else { return };
    for p in paths {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let size = std::fs::metadata(&p).map_or(0, |m| m.len());
        let made = if size > 40 << 20 { Err("it is too large".to_string()) } else { std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| file(&name, b)) };
        let mut c = chat();
        if c.attached.len() >= MOST {
            c.items.push(super::Item::Error("That is enough for one message: send it first.".into()));
            return;
        }
        match made {
            Ok(a) => c.attached.push(a),
            Err(e) => c.items.push(super::Item::Error(format!("{name} cannot be attached: {e}."))),
        }
    }
}

pub(super) fn file(name: &str, bytes: Vec<u8>) -> Result<Attachment, String> {
    let mime = match &bytes[..] {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    };
    let made = |text: String, image| Attachment { title: name.to_string(), text, image, pin: None, number: 0, path: None };
    if let Some(m) = mime {
        let image = if bytes.len() <= MOST_PICTURE { (m.to_string(), mcp::base64(&bytes)) } else { smaller(m, &bytes)? };
        return Ok(made(format!("A picture that the user attached: {name}"), Some(image)));
    }
    let text = String::from_utf8(bytes).map_err(|_| "it is neither a picture nor a text")?;
    if text.len() > MOST_TEXT {
        return Err("the text is too long".into());
    }
    Ok(made(format!("A file that the user attached, {name}:\n{text}"), None))
}

/// A photo, small enough to be sent.
fn smaller(mime: &str, bytes: &[u8]) -> Result<(String, String), String> {
    use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
    let img = Image::from_buffer(bytes, ImageType::MimeType(mime), CompressedImageFormats::NONE, true, ImageSampler::Default, bevy::asset::RenderAssetUsages::MAIN_WORLD).map_err(|_| "pictures of this kind must be smaller than 3.5 MB")?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    let data = img.data.filter(|d| d.len() == w * h * 4 && w * h > 0).ok_or("the picture cannot be read")?;
    for side in [1400usize, 1000, 700] {
        let k = (w.max(h) as f64 / side as f64).max(1.0);
        let (nw, nh) = (((w as f64 / k) as usize).max(1), ((h as f64 / k) as usize).max(1));
        let mut px = Vec::with_capacity(nw * nh * 3);
        for y in 0..nh {
            for x in 0..nw {
                // The mean of what becomes one point.
                let (x0, x1) = ((x as f64 * k) as usize, (((x + 1) as f64 * k) as usize).clamp((x as f64 * k) as usize + 1, w));
                let (y0, y1) = ((y as f64 * k) as usize, (((y + 1) as f64 * k) as usize).clamp((y as f64 * k) as usize + 1, h));
                let mut sum = [0u32; 3];
                for v in y0..y1 {
                    for u in x0..x1 {
                        for c in 0..3 {
                            sum[c] += u32::from(data[(v * w + u) * 4 + c]);
                        }
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)) as u32;
                px.extend(sum.map(|s| (s / n) as u8));
            }
        }
        let (m, b) = mcp::png_of(nw, nh, &px);
        if b.len() / 4 * 3 <= MOST_PICTURE {
            return Ok((m, b));
        }
    }
    Err("it is too large".into())
}
