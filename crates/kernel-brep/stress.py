#!/usr/bin/env python3
"""The same made-up solids by both kernels, and where they differ.

  stress.py <occt program> <our program> <kinds or *> <first seed> <count>

The programs are the examples `stress` of mendy-kernel and `stressb` of
mendy-brep. Each prints one line for each step of a case and, when the case
is over, `seed.end|kind|steps|ok` (or PANIC). Every case asked for is looked
for in both, whatever either printed: a case that has no end line, that
takes longer than LIMIT seconds, kills its program or panics is not
complete, and is told apart from a step the kernel turned down.

STRICT=1: exit with 1 where ours turns down what OCCT makes, differs, gives
numbers that are not finite, or where any case of either program is not
complete (no line, missing steps, died, hangs, panic), or the script itself
failed somewhere. Without a program at both paths nothing can be compared:
that fails as well.

WRAP="<command>": each program run by it, as with WRAP="systemd-run --user
--scope -q -p MemoryMax=2500M": one that takes all the memory dies alone.
"""
import json, math, os, subprocess, sys, threading, queue, traceback
LIMIT = float(os.environ.get("LIMIT", "15"))
KINDS = ["bool", "grid", "long", "chain", "fillet", "chamfer", "shell", "offset", "draft", "revolve", "loft", "sweep"]
STEP = 10
# (Lines of OCCT kept with CACHE are of this form: older ones are not used.)
FORM = 2


def run(prog, kind, first, count):
    """What the program said about each case: {seed: {"steps": {step: fields},
    "notes": [...], "end": steps or None, "fate": None, or why it is not
    complete}}."""
    cases = {s: {"steps": {}, "notes": [], "end": None, "fate": None} for s in range(first, first + count)}
    at, end = first, first + count
    while at < end:
        p = subprocess.Popen(os.environ.get("WRAP", "").split() + [prog, kind, str(at), str(end - at)], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env={**os.environ, "RUST_BACKTRACE": "0", **({"FINE": "1"} if "brep" in prog or "stressb" in prog else {})})
        q = queue.Queue()
        threading.Thread(target=lambda p=p, q=q: ([q.put(l) for l in p.stdout], q.put(None)), daemon=True).start()
        # The case going on: the one after the last that ended.
        now, why = at, "DIED"
        while True:
            try:
                l = q.get(timeout=LIMIT)
            except queue.Empty:
                why = "HANGS"; p.kill(); p.wait(); break
            if l is None:
                p.wait()
                why = None if p.returncode == 0 else f"DIED ({p.returncode})"
                break
            f = l.rstrip("\n").split("|")
            if len(f) < 3 or f[1] != kind or "." not in f[0]: continue
            seed, step = f[0].split(".", 1)
            try: seed = int(seed)
            except ValueError: continue
            c = cases.get(seed)
            if c is None: continue
            if step == "end":
                c["end"] = int(f[2]) if f[2].isdigit() else None
                if len(f) > 3 and f[3] != "ok": c["fate"] = f[3]
                now = seed + 1
            elif step == "0":
                c["notes"].append("|".join(f[2:]))
                now = seed
            elif step.isdigit() and len(f) >= 8:
                c["steps"][int(step)] = f[2:]
                now = seed
        if now >= end: break
        if why is None:
            # It stopped as if all were done, but they were not.
            for s in range(now, end):
                cases[s]["fate"] = "MISSING"
            break
        cases[now]["fate"] = why
        at = now + 1
    return cases


def num(f):
    """The numbers of a step; None where the kernel turned it down; "broken"
    where they are not all there or not finite (a mesh that could not be
    made is NaN)."""
    if f[0] == "-": return None
    try: v = [float(x) for x in f[:5]]
    except (ValueError, IndexError): return "broken"
    return v if all(math.isfinite(x) for x in v) else "broken"


def main():
    if len(sys.argv) != 6:
        sys.exit(__doc__)
    occt, ours, kinds, first, count = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5])
    kinds = KINDS if kinds == "*" else kinds.split(",")
    unknown = [k for k in kinds if k not in KINDS]
    problems = []
    if unknown: problems.append(f"no such kinds: {', '.join(unknown)}")
    if count <= 0: problems.append("no cases asked for")
    for w, p in (("occt", occt), ("ours", ours)):
        if not os.access(p, os.X_OK): problems.append(f"{w}: no program at {p}")
    jobs, res, lock = queue.Queue(), {"o": {}, "m": {}}, threading.Lock()
    for k in kinds:
        for a in range(first, first + count, STEP):
            for w, p in (("o", occt), ("m", ours)):
                if os.access(p, os.X_OK): jobs.put((w, p, k, a, min(STEP, first + count - a)))
    def work():
        while True:
            try: w, p, k, a, n = jobs.get_nowait()
            except queue.Empty: return
            try:
                # OCCT's answers stay the same: CACHE=<folder> keeps them.
                keep = os.environ.get("CACHE") and w == "o" and os.path.join(os.environ["CACHE"], f"v{FORM}-{k}-{a}-{n}.json")
                if keep and os.path.exists(keep):
                    r = {int(s): {**c, "steps": {int(i): x for i, x in c["steps"].items()}} for s, c in json.load(open(keep)).items()}
                else:
                    r = run(p, k, a, n)
                    if keep and all(c["fate"] is None for c in r.values()): json.dump(r, open(keep, "w"))
                with lock: res[w].update({(k, s): c for s, c in r.items()})
            except Exception:
                with lock: problems.append(f"{'occt' if w == 'o' else 'ours'} {k} {a}+{n}: the script failed: " + traceback.format_exc().strip().splitlines()[-1])
    t = [threading.Thread(target=work) for _ in range(int(os.environ.get("JOBS", "3")))]
    [x.start() for x in t]; [x.join() for x in t]
    o, m = res["o"], res["m"]
    bad = 0
    nothing = {"steps": {}, "notes": [], "end": None, "fate": "NOT RUN"}
    for k in kinds:
        if k in unknown: continue
        n = {"both": 0, "ours fails": 0, "occt fails": 0, "both fail": 0, "differ": 0, "broken": 0, "ours incomplete": 0, "occt incomplete": 0}
        tell, to, tm = [], 0, 0
        for seed in range(first, first + count):
            co, cm = o.get((k, seed), nothing), m.get((k, seed), nothing)
            replay = f"({os.path.basename(ours)} {k} {seed} 1)"
            line = lambda c, s: " ".join((c["steps"].get(s) or ["none"])[:3] + (c["steps"].get(s) or [""] * 6)[4:])
            say = lambda w, s: tell.append(f"  {w:10} {seed}.{s:<6} {replay} occt {line(co, s)[:110]}  |  ours {line(cm, s)[:150]}")
            # Whole cases first: did each program get through it?
            for c, w in ((cm, "ours"), (co, "occt")):
                if c["fate"] or c["end"] is None:
                    n[f"{w} incomplete"] += 1
                    tell.append(f"  {w.upper() + ' ' + (c['fate'] or 'NO END'):10} {seed:<8} {replay}")
                elif sorted(c["steps"]) != list(range(1, c["end"] + 1)):
                    n[f"{w} incomplete"] += 1
                    tell.append(f"  {w.upper() + ' STEPS':10} {seed:<8} {replay} said {c['end']} steps, has {sorted(c['steps'])}")
            # What our own checks found wrong (a sweep of the wrong size).
            for x in cm["notes"]:
                n["broken"] += 1; tell.append(f"  {'NOTE':10} {seed:<8} {replay} ours {x[:150]}")
            for s in sorted(set(co["steps"]) | set(cm["steps"])):
                fo, fm = co["steps"].get(s), cm["steps"].get(s)
                if fo is None or fm is None:
                    # Where one turned an earlier step down the other may go on:
                    # counted at that step. A case not complete is counted
                    # above; else a step is left out with nothing turned down.
                    c, w = (co, "occt") if fo is None else (cm, "ours")
                    if not c["fate"] and c["end"] is not None and not any(num(c["steps"][i]) is None for i in c["steps"] if i < s):
                        n[f"{w} incomplete"] += 1; say(f"{w.upper()} LEFT", s)
                    continue
                a, b = num(fo), num(fm)
                if a == "broken" or b == "broken":
                    n["broken"] += 1; say("BROKEN", s)
                elif a and b:
                    to += a[3]; tm += b[3]
                    # OCCT's volume under a turned or lofted spline is off by up to 1 %.
                    tol = (1.5e-2 if k in ("revolve", "loft", "sweep") else 2e-4) * max(abs(a[0]), abs(b[0]), 0.05)
                    if abs(a[0] - b[0]) > tol: n["differ"] += 1; say("DIFFER", s)
                    elif abs(b[4] - b[0]) > 3e-3 * max(abs(b[0]), 1.0): n["differ"] += 1; say("MESH", s)
                    elif fm[5]: n["differ"] += 1; say("NOT VALID", s)
                    else: n["both"] += 1
                elif a: n["ours fails"] += 1; say("OURS", s)
                elif b: n["occt fails"] += 1; os.environ.get("ALL") and say("OCCT", s)
                else: n["both fail"] += 1
        print(f"{k:8} " + ", ".join(f"{x} {y}" for x, y in n.items()) + f"   ms: occt {to:.0f}, ours {tm:.0f}")
        for x in tell[: int(os.environ.get("SHOW", "12"))]: print(x)
        bad += n["ours fails"] + n["differ"] + n["broken"] + n["ours incomplete"] + n["occt incomplete"]
    for x in problems: print("PROBLEM", x)
    if os.environ.get("STRICT") and (bad or problems):
        print(f"STRICT: {bad} cases not as they should be, {len(problems)} problems"); sys.exit(1)


main()
