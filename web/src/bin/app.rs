//! Mendy CAD in the browser.

use mendy_app::platform::{self, Host};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
export function pick(accept, done) {
  const input = document.createElement("input");
  input.type = "file";
  if (accept) input.accept = accept;
  // Safari forgets inputs that are not part of the page.
  input.style.display = "none";
  document.body.append(input);
  // The keys go to the drawing area again afterwards.
  const back = () => document.getElementById("view")?.focus();
  input.onchange = async () => {
    const file = input.files[0];
    input.remove();
    back();
    if (file) done(file.name, new Uint8Array(await file.arrayBuffer()));
  };
  input.oncancel = () => { input.remove(); back(); };
  input.click();
}
export function download(name, bytes) {
  const url = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 60000);
}
export function show_pdf(name, bytes) {
  const url = URL.createObjectURL(new Blob([bytes], { type: "application/pdf" }));
  // A blocked new tab: download it instead of leaving the page and the work.
  if (!window.open(url)) {
    const a = document.createElement("a");
    a.href = url;
    a.download = name;
    a.click();
  }
  setTimeout(() => URL.revokeObjectURL(url), 600000);
}
export function local_seconds() {
  return Date.now() / 1000 - new Date().getTimezoneOffset() * 60;
}
export function ask(text) {
  return confirm(text);
}
// Unsaved work, in case the tab is closed. Storage may be full or turned off.
const KEY = "mendy-cad-work";
export function keep(name, text) {
  try {
    if (name) localStorage.setItem(KEY, JSON.stringify({ name, text, when: new Date().toLocaleString() }));
    else localStorage.removeItem(KEY);
  } catch (e) {
    console.warn("The work could not be kept in the browser:", e?.message ?? e);
  }
}
// Documents saved in the browser: their text in "text", and what the list
// shows in "info", so that listing them does not read them all.
let opened = null;
function files() {
  opened ??= new Promise((ok, no) => {
    const r = indexedDB.open("mendy-cad-files", 1);
    r.onupgradeneeded = () => {
      r.result.createObjectStore("text");
      r.result.createObjectStore("info", { keyPath: "name" });
    };
    r.onsuccess = () => ok(r.result);
    r.onerror = () => { opened = null; no(r.error); };
  });
  return opened;
}
async function work(mode, f) {
  const db = await files();
  return new Promise((ok, no) => {
    const t = db.transaction(["text", "info"], mode);
    let out;
    f(t.objectStore("text"), t.objectStore("info"), (v) => (out = v));
    t.oncomplete = () => ok(out);
    t.onerror = () => no(t.error);
    t.onabort = () => no(t.error ?? new Error("cancelled"));
  });
}
const why = (e) => String(e?.message ?? e ?? "unknown").replace(/^\w*Error: /, "");
let asked = false;
export function files_put(name, text, done) {
  // Ask once that the browser does not clear them when space runs short.
  if (!asked) { asked = true; navigator.storage?.persist?.().catch(() => {}); }
  work("readwrite", (t, i) => {
    t.put(text, name);
    i.put({ name, size: text.length, time: Date.now() });
  }).then(() => done(true, ""), (e) => done(false, e?.name === "QuotaExceededError" ? "the browser has no room left" : why(e)));
}
export function files_list(done) {
  work("readonly", (t, i, set) => {
    const r = i.getAll();
    r.onsuccess = () => set(r.result);
  }).then((l) => done(JSON.stringify((l ?? []).map((f) => ({ ...f, when: new Date(f.time).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }) })))), () => done("[]"));
}
export function files_get(name, done) {
  work("readonly", (t, i, set) => {
    const r = t.get(name);
    r.onsuccess = () => set(r.result);
  }).then((text) => (typeof text === "string" ? done(true, text) : done(false, "it is not there any more")), (e) => done(false, why(e)));
}
export function files_remove(name, done) {
  work("readwrite", (t, i) => {
    t.delete(name);
    i.delete(name);
  }).then(() => done(), () => done());
}
// Tablet mode: what points at the screen. A stylus near the screen (hovering
// or down) makes touches the palm resting on it.
let penAt = -1e9, penDown = false;
for (const kind of ["pointerdown", "pointermove", "pointerover", "pointerup", "pointercancel", "pointerleave"]) {
  addEventListener(kind, (e) => {
    if (e.pointerType !== "pen") return;
    penAt = performance.now();
    if (kind === "pointerdown") penDown = true;
    else if (kind !== "pointermove" && kind !== "pointerover") penDown = false;
  }, { capture: true, passive: true });
}
const coarseQuery = matchMedia("(pointer: coarse)");
export function coarse() {
  return coarseQuery.matches;
}
export function pen_near() {
  return penDown || performance.now() - penAt < 500;
}
export function fullscreen() {
  if (document.fullscreenElement) document.exitFullscreen?.().catch(() => {});
  else document.documentElement.requestFullscreen?.().catch(() => {});
}
// The text field egui types through: with "none", no screen keyboard comes
// up for it (the app's number pad types instead).
export function soft_keyboard(on) {
  document.getElementById("egui_text_agent")?.setAttribute("inputmode", on ? "text" : "none");
}
// As JSON, ["name", "text", "when"], or "" when nothing was kept.
export function kept() {
  try {
    const w = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (w && typeof w.name === "string" && typeof w.text === "string") return JSON.stringify([w.name, w.text, String(w.when ?? "")]);
  } catch {}
  return "";
}
"#)]
extern "C" {
    fn pick(accept: &str, done: JsValue);
    fn download(name: &str, bytes: Vec<u8>);
    fn ask(text: &str) -> bool;
    fn show_pdf(name: &str, bytes: Vec<u8>);
    fn local_seconds() -> f64;
    #[wasm_bindgen(js_name = keep)]
    fn keep_js(name: &str, text: &str);
    #[wasm_bindgen(js_name = kept)]
    fn kept_js() -> String;
    fn files_put(name: &str, text: &str, done: JsValue);
    fn files_list(done: JsValue);
    fn files_get(name: &str, done: JsValue);
    fn files_remove(name: &str, done: JsValue);
    fn coarse() -> bool;
    fn pen_near() -> bool;
    fn fullscreen();
    fn soft_keyboard(on: bool);
}

fn main() {
    mendy_web::link_kernel();
    platform::set_host(Host {
        pick: |accept, done| pick(&accept, Closure::once_into_js(move |name: String, bytes: Vec<u8>| done(name, bytes))),
        download: |name, bytes| download(name, bytes.to_vec()),
        confirm: |text| ask(text),
        show_pdf: |name, bytes| show_pdf(name, bytes.to_vec()),
        now: || local_seconds(),
        keep: |name, text| keep_js(name, text),
        kept: || serde_json::from_str::<(String, String, String)>(&kept_js()).ok(),
        files_put: |name, text, done| files_put(name, text, Closure::once_into_js(move |ok: bool, why: String| done(if ok { Ok(()) } else { Err(why) }))),
        files_list: |done| files_list(Closure::once_into_js(move |json: String| done(json))),
        files_get: |name, done| files_get(name, Closure::once_into_js(move |ok: bool, text: String| done(if ok { Ok(text) } else { Err(text) }))),
        files_remove: |name, done| files_remove(name, Closure::once_into_js(move || done())),
        coarse: || coarse(),
        pen_near: || pen_near(),
        fullscreen: || fullscreen(),
        soft_keyboard: |on| soft_keyboard(on),
    });
    // With OpenCASCADE, its constructors must run exactly once. Bevy runs all
    // there are when it collects its reflected types in App::new(), so they
    // must not be called here as well; only then is the kernel usable.
    mendy_app::run();
}

/// The page asks this before it closes.
#[wasm_bindgen]
pub fn has_unsaved() -> bool {
    platform::has_unsaved()
}

