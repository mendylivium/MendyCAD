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
  input.onchange = async () => {
    const file = input.files[0];
    input.remove();
    if (file) done(file.name, new Uint8Array(await file.arrayBuffer()));
  };
  input.oncancel = () => input.remove();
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
    });
    // The constructors of OpenCASCADE must run exactly once. Bevy runs all
    // there are when it collects its reflected types in App::new(), so they
    // must not be called here as well; only then is the kernel usable.
    mendy_app::run();
}

/// The page asks this before it closes.
#[wasm_bindgen]
pub fn has_unsaved() -> bool {
    platform::has_unsaved()
}

