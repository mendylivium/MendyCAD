"""Pipe Run: an example Mendy CAD plugin that works in assemblies. Mendy
sends one line of JSON on stdin; this answers with lines of JSON on stdout.
See ../README.md.

  run     makes a feature ("feature": "Pipe Run") in the assembly's tree,
          in a CommandManager tab of the plugin's own ("ribbon": "Piping").
          The path is an input of kind "points". Each pipe and elbow is a
          component made with a tag, so that it is replaced, not doubled,
          when the feature is edited or follows a pump that was moved.
  fitting a feature too: a flange, valve or cap, made with ports, so that a
          run or the next fitting snaps to it. The "library" of plugin.json
          offers it in the sizes used most, to drag onto a port.
  check   asks Mendy a question while it runs ("asks": true).
  list    a panel: the cut lengths and the elbows.
"""
import json
import math
import sys

# Outside diameter and wall, mm (EN 10220, the usual walls).
SIZES = {
    "DN15": (21.3, 2.6), "DN20": (26.9, 2.6), "DN25": (33.7, 3.2), "DN32": (42.4, 3.2), "DN40": (48.3, 3.2),
    "DN50": (60.3, 3.6), "DN65": (76.1, 3.6), "DN80": (88.9, 4.0), "DN100": (114.3, 4.5), "DN150": (168.3, 5.6),
    "DN200": (219.1, 6.3),
}


# Plate flanges, PN 16: outside, bolt circle, holes, their size, thickness; and
# the length of a short gate valve between its faces. Simplified.
FLANGES = {
    "DN15": (95, 65, 4, 14, 16, 115), "DN20": (105, 75, 4, 14, 18, 120), "DN25": (115, 85, 4, 14, 18, 125), "DN32": (140, 100, 4, 18, 18, 130),
    "DN40": (150, 110, 4, 18, 18, 140), "DN50": (165, 125, 4, 18, 18, 150), "DN65": (185, 145, 8, 18, 18, 170), "DN80": (200, 160, 8, 18, 20, 180),
    "DN100": (220, 180, 8, 18, 20, 190), "DN150": (285, 240, 8, 22, 22, 210), "DN200": (340, 295, 12, 22, 24, 230),
}


def say(**what):
    print(json.dumps(what), flush=True)


def add(a, b, k=1.0):
    return [x + k * y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def unit(a):
    n = math.sqrt(dot(a, a))
    return [x / n for x in a] if n > 1e-9 else None


def ring(center, od, wall):
    return [{"type": "circle", "center": center, "diameter": od}, {"type": "circle", "center": center, "diameter": round(od - 2 * wall, 4)}]


def pipe(od, wall, length):
    """A straight pipe, from the origin along +Z."""
    return [{"tool": "create_sketch", "args": {"plane": "front", "name": "Section", "entities": ring([0, 0], od, wall)}},
            {"tool": "extrude", "args": {"sketch": "Section", "depth": length, "name": "Pipe"}}]


def elbow(od, wall, radius, angle):
    """An elbow, from the origin along +Z, bending toward +X."""
    axis = {"type": "line", "from": [radius, -radius], "to": [radius, radius], "construction": True}
    return [{"tool": "create_sketch", "args": {"plane": "front", "name": "Section", "entities": ring([0, 0], od, wall) + [axis]}},
            {"tool": "revolve", "args": {"sketch": "Section", "angle_deg": angle, "name": "Elbow"}}]


def pieces(run):
    """The pipes and elbows of a run: (tag, name, steps, place, z axis, x axis, length)."""
    od, wall = SIZES[run["size"]]
    radius = round(od * run["bend"], 2)
    points = [p["at"] for p in run["points"]]
    # Points on a straight line are no corners.
    path = [points[0]]
    for a, b, c in zip(points, points[1:], points[2:]):
        u, v = unit(add(b, a, -1)), unit(add(c, b, -1))
        if u and v and dot(u, v) < 1 - 1e-9:
            path.append(b)
    path.append(points[-1])
    dirs = [unit(add(b, a, -1)) for a, b in zip(path, path[1:])]
    if None in dirs:
        raise ValueError("Two points of the path are at the same place.")
    cut = [0.0]  # how much of the pipes an elbow takes, at each point
    for n, (u, v) in enumerate(zip(dirs, dirs[1:])):
        turn = math.acos(max(-1.0, min(1.0, dot(u, v))))
        if turn > math.radians(150):
            raise ValueError(f"The path turns back on itself at point {n + 2}.")
        cut.append(radius * math.tan(turn / 2))
    cut.append(0.0)
    out = []
    for n, u in enumerate(dirs):
        length = round(math.dist(path[n], path[n + 1]) - cut[n] - cut[n + 1], 3)
        if length < -1e-3:
            raise ValueError(f"Points {n + 1} and {n + 2} are too near each other for elbows of radius {radius:g} mm.")
        if length > 0.01:
            out.append((f"pipe{n + 1}", f"Pipe {run['size']} {od:g} x {wall:g} L{length:g}", pipe(od, wall, length), add(path[n], u, cut[n]), u, None, length))
    for n, (u, v) in enumerate(zip(dirs, dirs[1:])):
        angle = round(math.degrees(math.acos(max(-1.0, min(1.0, dot(u, v))))), 4)
        out.append((f"elbow{n + 1}", f"Elbow {run['size']} {angle:g} deg R{radius:g}", elbow(od, wall, radius, angle), add(path[n + 1], u, -cut[n + 1]), u, add(v, u, -dot(u, v)), None))
    return out


def run_of(inputs):
    size = inputs["size"]
    if size not in SIZES:  # "As the port"
        size = next((p["port"]["size"] for p in inputs["points"] if p.get("port", {}).get("size") in SIZES), "DN40")
    return {"points": [{"at": p["point"]} for p in inputs["points"]], "size": size, "bend": 1.0 if inputs["bend"].startswith("Short") else 1.5}


def command_run(req):
    """All of the run, from its inputs alone: Mendy asks again when they are
    edited, or when a pump the path was clicked on has moved. What has the
    same tag and the same steps as before stays; what is not named goes."""
    run = run_of(req["inputs"])
    made = pieces(run)
    steps = []
    for tag, name, how, at, z, x, _ in made:
        args = {"tag": tag, "name": name, "steps": how, "position": at, "z_axis": z}
        if x:
            args["x_axis"] = x
        steps.append({"tool": "make_component", "args": args})
    length = sum(p[6] or 0 for p in made)
    told = f"{length:g} mm of {run['size']} pipe, {sum(p[6] is None for p in made)} elbows"
    others = sorted({p["port"]["size"] for p in req["inputs"]["points"] if p.get("port", {}).get("size") not in (None, "", run["size"])})
    if others:
        told += f". A port on the path is {', '.join(others)}."
    say(ok=True, message=told, edit={"steps": steps})


def flange(size, z):
    """A plate flange from z on: its ring and its bolt holes."""
    od, circle, n, hole, t, _ = FLANGES[size]
    bore = SIZES[size][0]
    turn = [math.pi * (2 * k + 1) / n for k in range(n)]
    holes = [{"type": "circle", "center": [round(circle / 2 * math.cos(a), 4), round(circle / 2 * math.sin(a), 4)], "diameter": hole} for a in turn]
    name = f"Flange at {z:g}"
    plane = "front" if z == 0 else name + " plane"
    first = [] if z == 0 else [{"tool": "reference_plane", "args": {"base": "front", "offset": z, "name": plane}}]
    return first + [
        {"tool": "create_sketch", "args": {"plane": plane, "name": name, "entities": [{"type": "circle", "center": [0, 0], "diameter": od}, {"type": "circle", "center": [0, 0], "diameter": bore}] + holes}},
        {"tool": "extrude", "args": {"sketch": name, "depth": t}}]


def fitting(kind, size):
    """A fitting's name, steps, and its ports: the first is put against what
    it is dropped on, the others are where the next one goes."""
    od, wall = SIZES[size]
    port = {"size": size, "kind": "pipe"}
    start = {"name": "in", "at": [0, 0, 0], "direction": [0, 0, -1], **port}
    if kind == "Cap":
        return f"Cap {size}", [{"tool": "cylinder", "args": {"base": [0, 0, 0], "axis": "z", "diameter": od, "height": round(3 * wall, 3)}}], [start]
    face, t, length = FLANGES[size][0], FLANGES[size][4], FLANGES[size][5]
    if kind == "Plate flange":
        return f"Flange {size} PN16", flange(size, 0), [start, {"name": "out", "at": [0, 0, t], "direction": [0, 0, 1], **port}]
    body, top = round(od * 1.5, 2), round(face * 1.1, 2)
    steps = flange(size, 0) + flange(size, length - t) + [
        {"tool": "reference_plane", "args": {"base": "front", "offset": t, "name": "Body plane"}},
        {"tool": "create_sketch", "args": {"plane": "Body plane", "name": "Body", "entities": ring([0, 0], body, (body - od) / 2)}},
        {"tool": "extrude", "args": {"sketch": "Body", "depth": length - 2 * t}},
        {"tool": "cylinder", "args": {"base": [od * 0.6, 0, length / 2], "axis": "x", "diameter": round(od * 0.6, 2), "height": round(top - od * 0.6, 2)}},
        {"tool": "cylinder", "args": {"base": [top, 0, length / 2], "axis": "x", "diameter": face, "height": 10}}]
    return f"Gate Valve {size}", steps, [start, {"name": "out", "at": [0, 0, length], "direction": [0, 0, 1], **port}]


def command_fitting(req):
    i = req["inputs"]
    at = i["at"][0]
    size = at.get("port", {}).get("size")
    size = size if size in SIZES else i["size"]
    name, steps, ports = fitting(i["type"], size)
    args = {"tag": "body", "name": name, "steps": steps, "ports": ports, "position": at["point"], "z_axis": at.get("direction") or [0, 0, 1]}
    say(ok=True, message=name, edit={"steps": [{"tool": "make_component", "args": args}]})


def command_check(req):
    own = {c["name"] for c in req["model"]["components"] if "tag" in c}
    if not own:
        return say(ok=True, message="There are no pipe runs in this assembly.")
    say(progress=0.3, message="Looking for interference")
    say(id=1, ask="check_interference")
    answer = json.loads(sys.stdin.readline())
    if "error" in answer:
        return say(error=answer["error"])
    hits = [o for o in answer["result"]["overlaps"] if any(o[k].startswith(n) for k in "ab" for n in own)]
    if not hits:
        return say(ok=True, message="No pipe runs into anything.")
    say(ok=True, message="\n".join(f"{o['a']} and {o['b']}: {o['volume_mm3']:g} mm³" for o in hits[:20]))


def panel_list(req):
    items = []
    for f in req["features"]:
        if f["command"] != "run":
            items.append({"kind": "label", "text": f"{f['name']}: {f['inputs']['type']}"})
            continue
        run = run_of(f["inputs"])
        parts = pieces(run)
        cuts = [[p[0], p[6]] for p in parts if p[6] is not None]
        items += [{"kind": "heading", "text": f"{f['name']}: {run['size']}"},
                  {"kind": "table", "id": f"run{f['id']}", "columns": ["", "Cut length, mm"], "rows": cuts + [["total", round(sum(c[1] for c in cuts), 3)]]},
                  {"kind": "label", "text": f"{len(parts) - len(cuts)} elbows", "weak": True}]
    if not items:
        items = [{"kind": "label", "text": "No pipe runs yet: Piping, Pipe Run."}]
    say(ok=True, panel={"title": "Pipe List", "items": items})


def main():
    # One line only: with "asks" the input stays open for the answers.
    req = json.loads(sys.stdin.readline())
    try:
        {"run": command_run, "fitting": command_fitting, "check": command_check, "list": panel_list}[req["command"]](req)
    except ValueError as e:
        say(error=str(e))


main()
