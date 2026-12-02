#!/usr/bin/env python3
"""Make web/dist ready to be put online: drop the function names from the
program and store it compressed, under a name of its own."""
import gzip
import hashlib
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
# Stored compressed under a name made from its contents: a host such as
# Cloudflare Pages takes no file over 25 MB, and the browser may keep it for
# good, since a new build gets a new name. The page unpacks it.
packed = gzip.compress(bytes(out), 9, mtime=0)
name = f"mendy-web-{hashlib.sha256(packed).hexdigest()[:12]}.wasm.gz"
for old in [*dist.glob("mendy-web*.wasm*"), *dist.glob("*.html.gz"), *dist.glob("*.js.gz")]:
    old.unlink()
(dist / name).write_bytes(packed)
page = dist / "index.html"
html = page.read_text()
assert "@WASM@" in html, "index.html has no place for the program"
page.write_text(html.replace("@WASM@", name))
(dist / "_headers").write_text(f"""/*
  X-Content-Type-Options: nosniff
/{name}
  Cache-Control: public, max-age=31536000, immutable
  Content-Type: application/octet-stream
/index.html
  Cache-Control: no-cache
/
  Cache-Control: no-cache
/mendy-web.js
  Cache-Control: no-cache
""")
print(f"{len(out) / 1e6:.2f} MB, download {len(packed) / 1e6:.2f} MB as {name}")
