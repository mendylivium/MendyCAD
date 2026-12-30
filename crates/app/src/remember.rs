//! The values a feature was last made with, offered again the next time
//! its command starts: an extrusion of 5 mm makes the next one 5 mm too.
//! Only numbers, switches and choices are kept; what a feature is made
//! from (sketches, edges, faces, planes) is picked anew each time.

use std::collections::HashMap;
#[cfg(not(test))]
use std::sync::Mutex;

use mendy_document::FeatureKind;
use serde_json::Value;

use crate::state::CadCmd;

#[cfg(not(test))]
static LAST: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

/// Fields that refer to other things, never carried over.
const REFS: &[&str] = &[
    "sketch", "sketches", "sketches2", "profile", "path", "curve", "centerline", "guides", "features", "feature", "from", "to", "plane", "axis", "base", "edge_axis", "dir", "tool", "tools", "edges",
    "edge", "faces", "face", "bodies", "body", "remove", "up_to", "contours", "id", "target", "neutral", "along", "ring", "refs", "line", "start_line", "boundary", "keep", "at", "center", "point",
    "points", "near", "origin", "normal", "mid", "onto", "up_to2", "thick", "second", "vary", "recent",
    // Seldom meant again.
    "twist_deg", "vertex", "near_csk", "far_csk",
    // A plain extrusion has straight sides, whatever the last one had.
    "draft_deg", "draft_outward", "clearance",
    // Off for one body, it would leave every later one apart, unseen: a
    // fillet at its foot then cuts into it instead of filling the corner.
    "merge",
    // Nearly always meant for one cut only: on by itself, the next one
    // leaves nothing but the profile. It starts off each time.
    "flip_side",
    // Delete Face closes the gap, unless it is told not to this time.
    "patch",
    // Comes with the end condition it belongs to.
    "up_to_offset",
];

/// Choices that need something picked with them.
const PICKED: &[&str] = &["UpToSurface", "OffsetFromSurface", "UpToVertex", "UpToBody", "Vertex"];

fn key(cmd: CadCmd) -> String {
    format!("{cmd:?}")
}

fn file() -> Option<std::path::PathBuf> {
    Some(crate::recent::dir()?.join("last_values.json"))
}

#[cfg(not(test))]
fn with<R>(f: impl FnOnce(&mut HashMap<String, Value>) -> R) -> R {
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(|| file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default());
    f(map)
}

// Tests run side by side: each remembers only its own.
#[cfg(test)]
thread_local! {
    static MINE: std::cell::RefCell<HashMap<String, Value>> = Default::default();
}

#[cfg(test)]
fn with<R>(f: impl FnOnce(&mut HashMap<String, Value>) -> R) -> R {
    MINE.with(|m| f(&mut m.borrow_mut()))
}

/// A new feature was made: its values are the ones offered next time.
pub fn keep(cmd: CadCmd, kind: &FeatureKind) {
    // Moved bodies start from nothing each time.
    if cmd == CadCmd::CopyBody {
        return;
    }
    let Ok(v) = serde_json::to_value(kind) else { return };
    let text = with(|m| {
        m.insert(key(cmd), v);
        serde_json::to_string(m).ok()
    });
    if let (Some(p), Some(t)) = (file(), text) {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, t);
    }
}

/// The values last used with this command, put into a new feature's draft.
pub fn offer(cmd: CadCmd, draft: &mut FeatureKind) {
    let Some(last) = with(|m| m.get(&key(cmd)).cloned()) else { return };
    let Ok(mut now) = serde_json::to_value(&*draft) else { return };
    merge(&mut now, &last);
    if let Ok(k) = serde_json::from_value::<FeatureKind>(now) {
        // Nothing it is made from may have changed.
        if k.inputs() == draft.inputs() {
            *draft = k;
        }
    }
}

fn merge(now: &mut Value, last: &Value) {
    match (now, last) {
        (Value::Object(n), Value::Object(l)) => {
            for (k, v) in n.iter_mut() {
                if let (false, Some(lv)) = (REFS.contains(&k.as_str()), l.get(k)) {
                    merge(v, lv);
                }
            }
        }
        (n @ Value::Number(_), Value::Number(l)) => *n = Value::Number(l.clone()),
        (Value::Bool(n), Value::Bool(l)) => *n = *l,
        (Value::String(n), Value::String(l)) if !PICKED.contains(&l.as_str()) => *n = l.clone(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mendy_document::extra::{Extra, ExtraKind};

    #[test]
    fn delete_face_always_starts_with_patch() {
        let cmd = CadCmd::Extra(ExtraKind::DeleteFace);
        keep(cmd, &FeatureKind::Extra(Extra::DeleteFace { faces: vec![], patch: false }));
        let mut next = FeatureKind::Extra(ExtraKind::DeleteFace.draft());
        offer(cmd, &mut next);
        assert!(matches!(next, FeatureKind::Extra(Extra::DeleteFace { patch: true, .. })));
    }
}
