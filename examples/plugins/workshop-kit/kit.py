"""Workshop Kit: an example Mendy CAD plugin with every kind of part a
plugin can have. Mendy sends one line of JSON on stdin; this answers with
lines of JSON on stdout. See ../README.md.

  round, pad   commands that change the open part ("edits": true): they
               answer "edit": {"steps": [...]}, made as one step to undo.
  boxes        a file format: "action": "import" reads a .boxes file into a
               part; "action": "export" writes the model's bounding box.
  info         a panel: it answers "panel": {"title", "items"}.
"""
import json
import os
import struct
import sys


def say(**what):
    print(json.dumps(what), flush=True)


def triangles(path):
    data = open(path, "rb").read()
    if len(data) >= 84:
        n = struct.unpack_from("<I", data, 80)[0]
        if 84 + 50 * n == len(data):
            for i in range(n):
                v = struct.unpack_from("<12f", data, 84 + 50 * i)
                yield v[3:6], v[6:9], v[9:12]
            return
    points = []
    for line in data.decode("utf-8", "replace").splitlines():
        words = line.split()
        if words[:1] == ["vertex"]:
            points.append(tuple(float(w) for w in words[1:4]))
            if len(points) == 3:
                yield tuple(points)
                points = []


def measure(path):
    """Bounding box, volume (mm³) and area (mm²) of an STL."""
    lo, hi = [float("inf")] * 3, [float("-inf")] * 3
    volume = area = 0.0
    for a, b, c in triangles(path):
        for p in (a, b, c):
            lo = [min(x, y) for x, y in zip(lo, p)]
            hi = [max(x, y) for x, y in zip(hi, p)]
        u = [b[i] - a[i] for i in range(3)]
        w = [c[i] - a[i] for i in range(3)]
        n = (u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0])
        area += 0.5 * sum(x * x for x in n) ** 0.5
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
    if lo[0] == float("inf"):
        return None
    return lo, hi, abs(volume), area


def round_edges(req):
    i = req.get("inputs", {})
    points = [e["point"] for e in i.get("edges", []) if "point" in e]
    if not points:
        return say(error="Pick the edges to round.")
    r = i.get("radius", 2)
    say(ok=True, message=f"{len(points)} edges rounded, R{r:g}",
        edit={"steps": [{"tool": "fillet", "args": {"edges": points, "radius": r}}]})


def pad(req):
    i = req.get("inputs", {})
    d, h = i.get("diameter", 10), i.get("height", 3)
    steps = []
    for f in i.get("faces", []):
        n, p = f.get("normal"), f.get("point")
        if not n or not p:
            return say(error=f"{f.get('name', 'A face')} is not flat: pads stand on flat faces.")
        axis = [k for k in range(3) if abs(abs(n[k]) - 1) < 1e-6]
        if not axis:
            return say(error=f"{f['name']} is not square to X, Y or Z.")
        k = axis[0]
        base = list(p)
        if n[k] < 0:
            base[k] -= h
        steps.append({"tool": "cylinder", "args": {"base": base, "axis": "xyz"[k], "diameter": d, "height": h}})
    if not steps:
        return say(error="Pick the faces to put pads on.")
    say(ok=True, message=f"{len(steps)} pads, {d:g} mm across", edit={"steps": steps})


def import_boxes(req):
    path = req["input"]
    steps = []
    for n, line in enumerate(open(path, encoding="utf-8"), 1):
        line = line.split("#")[0].replace(",", " ").split()
        if not line:
            continue
        if len(line) != 6:
            return say(error=f"Line {n}: give x y z width depth height.")
        x, y, z, w, dd, hh = (float(v) for v in line)
        steps.append({"tool": "box", "args": {"corner": [x, y, z], "size": [w, dd, hh]}})
    if not steps:
        return say(error="The file has no boxes.")
    name = os.path.splitext(os.path.basename(path))[0]
    say(ok=True, message=f"{len(steps)} boxes", part={"name": name, "steps": steps})


def export_boxes(req):
    m = measure(req["input"])
    if not m:
        return say(error="The model has no triangles.")
    lo, hi, _, _ = m
    size = [b - a for a, b in zip(lo, hi)]
    with open(req["output"], "w", encoding="utf-8") as f:
        f.write(f"# {req.get('document', '')}: its bounding box. x y z width depth height, in mm\n")
        f.write(" ".join(f"{v:.3f}" for v in lo + size) + "\n")
    say(ok=True, message=f"Wrote the box of {req.get('document', 'the model')}")


def panel(req):
    p = req["panel"]
    values = p.get("values", {})
    density = values.get("density", 7.85)
    if not req.get("input"):
        return say(ok=True, panel={"title": "Model Info", "items": [{"kind": "label", "text": "Open a part to see its size and mass.", "weak": True}]})
    m = measure(req["input"])
    if not m:
        return say(ok=True, panel={"title": "Model Info", "items": [{"kind": "label", "text": "The model has no bodies yet.", "weak": True}]})
    lo, hi, volume, area = m
    size = [b - a for a, b in zip(lo, hi)]
    mass = volume / 1000 * density
    message = ""
    if p.get("event", {}).get("type") == "button":
        out = os.path.join(req["work_dir"], "model-info.txt")
        with open(out, "w", encoding="utf-8") as f:
            f.write(f"{req.get('document', '')}\nSize {size[0]:.2f} x {size[1]:.2f} x {size[2]:.2f} mm\nVolume {volume:.1f} mm3\nArea {area:.1f} mm2\nMass {mass:.1f} g at {density} g/cm3\n")
        message = f"Written to {out}"
    say(ok=True, message=message, panel={"title": f"Model Info: {req.get('document', '')}", "items": [
        {"kind": "heading", "text": "Size"},
        {"kind": "table", "columns": ["", "mm"], "rows": [["X", round(size[0], 3)], ["Y", round(size[1], 3)], ["Z", round(size[2], 3)]]},
        {"kind": "separator"},
        {"kind": "label", "text": f"Volume {volume / 1000:.2f} cm³, area {area / 100:.2f} cm²"},
        {"id": "density", "label": "Density", "kind": "number", "default": 7.85, "min": 0.01, "max": 25, "step": 0.01, "unit": "g/cm³", "live": True},
        {"kind": "label", "text": f"Mass {mass:.1f} g"},
        {"kind": "button", "id": "report", "label": "Write Report"},
    ]})


def main():
    req = json.loads(sys.stdin.readline())
    cmd = req.get("command")
    if "panel" in req:
        return panel(req)
    if cmd == "boxes":
        return import_boxes(req) if req.get("action") == "import" else export_boxes(req)
    if cmd == "round":
        return round_edges(req)
    if cmd == "pad":
        return pad(req)
    say(error=f"Workshop Kit has no command {cmd}.")


if __name__ == "__main__":
    main()
