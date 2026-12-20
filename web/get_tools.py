#!/usr/bin/env python3
"""Fetch wasm-bindgen into a folder of its own and, asked for with "cpp", the
wasm C++ compiler, which only a build with OpenCASCADE needs.

The compiler is the one cadrum's OpenCASCADE was built with. It is published as
a public Docker image, of which only the two layers with /opt/wasi-sdk are
needed. Every download is checked against its SHA-256.
Usage: get_tools.py <folder> <wasm-bindgen version> [cpp]
"""
import hashlib
import json
import shutil
import sys
import tarfile
import urllib.request
from pathlib import Path, PurePosixPath

REPO = "lzpel/cross-wasm32-unknown-unknown"
INDEX = "sha256:4dc88df287da141e67588ba80ebf1d14d5cb24f5b05302c57b11b2a1e9bed1df"
PREFIX = PurePosixPath("opt/wasi-sdk")


class NoAuthOnRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return urllib.request.Request(newurl)


OPEN = urllib.request.build_opener(NoAuthOnRedirect)


def fetch(url, dest, headers=None, sha=None):
    """Download to a file, check it, and only then give it its name."""
    part = dest.with_name(dest.name + ".part")
    digest, got = hashlib.sha256(), 0
    with OPEN.open(urllib.request.Request(url, headers=headers or {})) as r, open(part, "wb") as f:
        while data := r.read(1 << 20):
            f.write(data)
            digest.update(data)
            got += len(data)
            print(f"\r  {got >> 20} MB", end="", flush=True)
    print()
    if sha and digest.hexdigest() != sha:
        part.unlink()
        sys.exit(f"{url}: the checksum does not match")
    part.rename(dest)


def registry(path, token):
    accept = "application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json"
    req = urllib.request.Request(f"https://ghcr.io/v2/{REPO}/{path}", headers={"Authorization": f"Bearer {token}", "Accept": accept})
    data = OPEN.open(req).read()
    if hashlib.sha256(data).hexdigest() != path.split("sha256:")[1]:
        sys.exit(f"{path}: the checksum does not match")
    return json.loads(data)


def unpack_layer(file, root):
    """Apply the part of an image layer under /opt/wasi-sdk."""
    with tarfile.open(file, "r:gz") as t:
        keep = []
        for m in t.getmembers():
            p = PurePosixPath(m.name)
            if p != PREFIX and PREFIX not in p.parents:
                continue
            # A layer deletes or replaces things by way of marker files.
            if p.name == ".wh..wh..opq":
                shutil.rmtree(root / p.parent, ignore_errors=True)
            elif p.name.startswith(".wh."):
                gone = root / p.parent / p.name[4:]
                if gone.is_dir() and not gone.is_symlink():
                    shutil.rmtree(gone)
                else:
                    gone.unlink(missing_ok=True)
            else:
                keep.append(m)
        t.extractall(root, members=keep, filter="tar")
        return len(keep)


def main():
    root, bindgen = Path(sys.argv[1]), sys.argv[2]
    root.mkdir(parents=True, exist_ok=True)
    if "cpp" in sys.argv[3:] and not (root / "sdk-ready").exists():
        print("Getting the C++ compiler (about 214 MB)")
        shutil.rmtree(root / "opt", ignore_errors=True)
        # The anonymous token that any public image needs.
        token = json.load(OPEN.open(f"https://ghcr.io/token?scope=repository:{REPO}:pull"))["token"]
        index = registry(f"manifests/{INDEX}", token)
        digest = next(m["digest"] for m in index["manifests"] if m["platform"]["architecture"] == "amd64")
        manifest = registry(f"manifests/{digest}", token)
        config = registry(f"blobs/{manifest['config']['digest']}", token)
        steps = [h["created_by"] for h in config["history"] if not h.get("empty_layer")]
        for layer, step in zip(manifest["layers"], steps, strict=True):
            if "dpkg -i wasi-sdk" not in step and "git clone" not in step:
                continue
            file = root / "layer.tgz"
            fetch(f"https://ghcr.io/v2/{REPO}/blobs/{layer['digest']}", file, {"Authorization": f"Bearer {token}"}, layer["digest"][7:])
            print(f"  {unpack_layer(file, root)} files")
            file.unlink()
        for need in ["bin/clang++", "bin/llvm-ar", "share/wasi-sysroot/lib/wasm32-wasip1/eh/libc++abi.a"]:
            if not (root / PREFIX / need).exists():
                sys.exit(f"The compiler is incomplete: {need} is missing.")
        (root / "sdk-ready").touch()
    tool = root / f"wasm-bindgen-{bindgen}"
    if not tool.exists():
        print(f"Getting wasm-bindgen {bindgen}")
        name = f"wasm-bindgen-{bindgen}-x86_64-unknown-linux-musl"
        url = f"https://github.com/wasm-bindgen/wasm-bindgen/releases/download/{bindgen}/{name}.tar.gz"
        file, sums = root / "bindgen.tgz", root / "bindgen.sha256"
        fetch(url + ".sha256sum", sums)
        fetch(url, file, sha=sums.read_text().split()[0])
        part = root / "bindgen.part"
        with tarfile.open(file, "r:gz") as t, t.extractfile(f"{name}/wasm-bindgen") as src, open(part, "wb") as dst:
            shutil.copyfileobj(src, dst)
        part.chmod(0o755)
        part.rename(tool)
        file.unlink()
        sums.unlink()


main()
