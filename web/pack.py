#!/usr/bin/env python3
"""Make web/dist ready to be put online: drop the function names from the
program and store it compressed, under a name of its own."""
import gzip
import hashlib
import shutil
from pathlib import Path

dist = Path(__file__).resolve().parent / "dist"


def leb(b, o):
    value = shift = 0
    while True:
        c = b[o]
        o += 1
        value |= (c & 127) << shift
        shift += 7
        if c < 128:
            return value, o


wasm = dist / "mendy-web_bg.wasm"
b = wasm.read_bytes()
assert b[:4] == b"\0asm", "not a WebAssembly file"
out, o = bytearray(b[:8]), 8
while o < len(b):
    start, kind = o, b[o]
    size, o = leb(b, o + 1)
    o += size
    # Section 0 holds names and notes only; nothing there is run.
    if kind != 0:
        out += b[start:o]
assert o == len(b), "the file is damaged"
# Stored compressed: a host such as Cloudflare Pages takes no file over 25 MB.
# The page unpacks it. The program and its JavaScript go into a folder named
# after their contents, so that they never change once online and the browser
# may keep them; only index.html points to the newest.
packed = gzip.compress(bytes(out), 9, mtime=0)
glue = dist / "mendy-web.js"
snippets = sorted(p for p in (dist / "snippets").rglob("*") if p.is_file())
h = hashlib.sha256(packed)
for p in [glue, *snippets]:
    h.update(str(p.relative_to(dist)).encode())
    h.update(p.read_bytes())
build = f"build-{h.hexdigest()[:12]}"
for old in [*dist.glob("build-*"), *dist.glob("mendy-web*.wasm*"), *dist.glob("*.gz")]:
    shutil.rmtree(old) if old.is_dir() else old.unlink()
(dist / build).mkdir()
(dist / build / "mendy-web.wasm.gz").write_bytes(packed)
glue.rename(dist / build / "mendy-web.js")
(dist / "snippets").rename(dist / build / "snippets")
page = dist / "index.html"
html = page.read_text()
assert "@BUILD@" in html, "index.html has no place for the program"
page.write_text(html.replace("@BUILD@", build))
(dist / "_headers").write_text("""/*
  X-Content-Type-Options: nosniff
/build-*
  Cache-Control: public, max-age=31536000, immutable
/
  Cache-Control: no-cache
/index.html
  Cache-Control: no-cache
""")
print(f"{len(out) / 1e6:.2f} MB, download {len(packed) / 1e6:.2f} MB, in {build}")
