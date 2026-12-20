#!/usr/bin/env python3
"""Every part under a folder built by both kernels, and where they differ.

    cargo build -p mendy-kernel --example real
    cargo build -p mendy-kernel-brep --example realb
    python3 crates/kernel-brep/compare.py ~/Documents [words of names...]
"""
import hashlib, os, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.join(HERE, "../../target/debug/examples")
LIMIT = int(os.environ.get("LIMIT", "180"))


def parts(top, words):
    seen = set()
    for at, _, names in sorted(os.walk(os.path.expanduser(top))):
        for n in sorted(names):
            p = os.path.join(at, n)
            if not n.endswith(".mendy") or words and not any(w in p for w in words):
                continue
            h = hashlib.md5(open(p, "rb").read()).digest()
            if h not in seen:
                seen.add(h)
                yield p


def run(job):
    which, p = job
    # OpenCASCADE's answers stay the same: CACHE=<folder> keeps them.
    keep = os.environ.get("CACHE") and which == "real" and os.path.join(os.environ["CACHE"], hashlib.md5(open(p, "rb").read()).hexdigest() + ".txt")
    if keep and os.path.exists(keep):
        return open(keep).read().split("|")
    try:
        o = subprocess.run([os.path.join(BIN, which), "-", "-", p], capture_output=True, text=True, timeout=LIMIT).stdout
    except subprocess.TimeoutExpired:
        return ["too slow"]
    out = o.strip().split("|")[1:] or ["crashed"]
    if keep and len(out) > 7:
        open(keep, "w").write("|".join(out))
    return out


def seconds(t):
    n, u = re.match(r"([\d.]+)(.*)", t).groups()
    return float(n) * {"s": 1, "ms": 1e-3, "µs": 1e-6}[u]


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    files = list(parts(sys.argv[1], sys.argv[2:]))
    with ThreadPoolExecutor(2) as x:
        occt, own = (list(x.map(run, [(b, p) for p in files])) for b in ("real", "realb"))
    same, time = 0, [0.0, 0.0]
    for p, a, b in zip(files, occt, own):
        diff = []
        if len(a) < 8 or len(b) < 8:
            diff.append(f"{a[0]} / {b[0]}")
        else:
            time[0] += seconds(a[6])
            time[1] += seconds(b[6])
            va, vb = float(a[0]), float(b[0])
            if abs(va - vb) > 1e-4 * max(abs(va), 1.0):
                diff.append(f"volume {a[0]} / {b[0]}")
            for i, what in ((2, "bodies"), (3, "faces"), (4, "edges"), (5, "errors")):
                if a[i] != b[i]:
                    diff.append(f"{what} {a[i]} / {b[i]}")
        if diff:
            print(os.path.basename(p)[:-6], "|", ", ".join(diff))
        else:
            same += 1
    print(f"{same} of {len(files)} alike; OpenCASCADE {time[0]:.1f} s, Mendy B-rep {time[1]:.1f} s")


main()
