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
export function show_pdf(bytes) {
  const url = URL.createObjectURL(new Blob([bytes], { type: "application/pdf" }));
  if (!window.open(url)) location.href = url;
  setTimeout(() => URL.revokeObjectURL(url), 600000);
}
export function local_seconds() {
  return Date.now() / 1000 - new Date().getTimezoneOffset() * 60;
}
export function ask(text) {
  return confirm(text);
}
"#)]
extern "C" {
    fn pick(accept: &str, done: JsValue);
    fn download(name: &str, bytes: Vec<u8>);
    fn ask(text: &str) -> bool;
    fn show_pdf(bytes: Vec<u8>);
    fn local_seconds() -> f64;
}

fn main() {
    mendy_web::link_kernel();
    platform::set_host(Host {
        pick: |accept, done| pick(&accept, Closure::once_into_js(move |name: String, bytes: Vec<u8>| done(name, bytes))),
        download: |name, bytes| download(name, bytes.to_vec()),
        confirm: |text| ask(text),
        show_pdf: |_, bytes| show_pdf(bytes.to_vec()),
        now: || local_seconds(),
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
