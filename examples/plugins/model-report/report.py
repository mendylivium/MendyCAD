"""Model Report: an example Mendy CAD plugin.

Mendy sends one line of JSON on stdin, with "input", the model as an STL
file in millimetres, and "work_dir", a folder for the files it makes.
The plugin answers with lines of JSON on stdout:
  {"progress": 0.5, "message": "..."}  while it works,
  {"ok": true, "message": "...", "files": ["..."]}  or  {"error": "..."}  at the end.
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


def main():
    request = json.loads(sys.stdin.readline())
    path = request.get("input")
    if not path:
        return say(error="Mendy sent no model.")
    lo, hi = [float("inf")] * 3, [float("-inf")] * 3
    volume = area = 0.0
    count = 0
    for a, b, c in triangles(path):
        count += 1
        for p in (a, b, c):
            lo = [min(x, y) for x, y in zip(lo, p)]
            hi = [max(x, y) for x, y in zip(hi, p)]
        u = [b[i] - a[i] for i in range(3)]
        w = [c[i] - a[i] for i in range(3)]
        n = (u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0])
        area += 0.5 * sum(x * x for x in n) ** 0.5
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
        if count % 20000 == 0:
            say(progress=0.5, message=f"{count} triangles read")
    if count == 0:
        return say(error="The model has no triangles.")
    size = [h - l for l, h in zip(lo, hi)]
    text = "\n".join([
        f"Model report: {request.get('document', '')}",
        f"Size:      {size[0]:.2f} x {size[1]:.2f} x {size[2]:.2f} mm",
        f"Volume:    {abs(volume):.2f} mm^3",
        f"Area:      {area:.2f} mm^2",
        f"Triangles: {count}",
        "",
    ])
    out = os.path.join(request["work_dir"], "report.txt")
    open(out, "w").write(text)
    say(ok=True, message=f"{size[0]:.1f} x {size[1]:.1f} x {size[2]:.1f} mm, {abs(volume) / 1000:.2f} cm³", files=[out])


if __name__ == "__main__":
    main()
