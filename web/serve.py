#!/usr/bin/env python3
"""Show web/dist, sending the compressed files. Usage: serve.py <address>"""
import sys
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

dist = Path(__file__).resolve().parent / "dist"


class Handler(SimpleHTTPRequestHandler):
    def __init__(self, *args):
        super().__init__(*args, directory=str(dist))

    def end_headers(self):
        # Ask each time whether the file changed, so a new build shows up.
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()

    def do_GET(self):
        path = self.path.split("?")[0]
        plain = Path(self.translate_path("/index.html" if path == "/" else path))
        packed = plain.with_name(plain.name + ".gz")
        fresh = packed.is_file() and plain.is_file() and packed.stat().st_mtime >= plain.stat().st_mtime
        if not fresh or "gzip" not in self.headers.get("Accept-Encoding", ""):
            return super().do_GET()
        tag = f'"{packed.stat().st_mtime_ns:x}-{packed.stat().st_size:x}"'
        if self.headers.get("If-None-Match") == tag:
            self.send_response(304)
            self.send_header("ETag", tag)
            self.end_headers()
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/wasm" if plain.suffix == ".wasm" else self.guess_type(str(plain)))
        self.send_header("Content-Encoding", "gzip")
        self.send_header("Content-Length", str(packed.stat().st_size))
        self.send_header("ETag", tag)
        self.end_headers()
        with packed.open("rb") as f:
            self.copyfile(f, self.wfile)


ThreadingHTTPServer((sys.argv[1], 8000), Handler).serve_forever()
