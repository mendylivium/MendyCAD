#!/usr/bin/env python3
"""Make web/dist smaller: drop the function names from the program and store it
compressed as well, for servers that can send it that way (serve.py does)."""
import gzip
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
wasm.write_bytes(out)
for f in sorted(dist.iterdir()):
    if f.suffix in (".wasm", ".js", ".html"):
        data = f.read_bytes()
        packed = gzip.compress(data, 9, mtime=0)
        f.with_name(f.name + ".gz").write_bytes(packed)
        print(f"{f.name:20} {len(data) / 1e6:7.2f} MB, download {len(packed) / 1e6:6.2f} MB")
