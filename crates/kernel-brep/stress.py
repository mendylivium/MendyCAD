#!/usr/bin/env python3
"""The same made-up solids by both kernels, and where they differ.

  stress.py <occt program> <our program> <kinds or *> <first seed> <count>

The programs are the examples `stress` of mendy-kernel and `stressb` of
mendy-brep. A case that takes longer than LIMIT seconds is given up.
Our volumes are held against a very fine mesh as well.
"""
import json, os, subprocess, sys, threading, queue
LIMIT = float(os.environ.get("LIMIT", "15"))
KINDS = ["bool", "grid", "chain", "fillet", "chamfer", "shell", "offset", "draft", "revolve", "loft", "sweep"]
STEP = 10

def run(prog, kind, first, count):
    """Lines by case; what hangs or dies is skipped."""
    out, at, end = {}, first, first + count
    while at < end:
        p = subprocess.Popen([prog, kind, str(at), str(end - at)], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env={**os.environ, "RUST_BACKTRACE": "0", **({"FINE": "1"} if "brep" in prog or "stressb" in prog else {})})
        q = queue.Queue()
        threading.Thread(target=lambda p=p, q=q: ([q.put(l) for l in p.stdout], q.put(None)), daemon=True).start()
        last, why = at, "DIED"
        while True:
            try: l = q.get(timeout=LIMIT)
            except queue.Empty:
                why = "HANGS"; p.kill(); p.wait(); break
            if l is None:
                p.wait()
                if p.returncode == 0: why = None
                break
            f = l.rstrip("\n").split("|")
            if len(f) < 8 or f[0].endswith(".0"): continue
            out[(f[1], f[0])] = f[2:]
            last = int(f[0].split(".")[0])
        if why is None: break
        # Which one it was: the next step of the last case that spoke.
        n = max([int(k[1].split(".")[1]) for k in out if k[0] == kind and k[1].startswith(f"{last}.")], default=0)
        out[(kind, f"{last}.{n + 1}")] = ["-", "-", "-", "0", "-", why]
        at = last + 1
    return out

def main():
    occt, ours, kinds, first, count = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5])
    kinds = KINDS if kinds == "*" else kinds.split(",")
    jobs, res, lock = queue.Queue(), {"o": {}, "m": {}}, threading.Lock()
    for k in kinds:
        for a in range(first, first + count, STEP):
            for w, p in (("o", occt), ("m", ours)):
                if os.path.exists(p): jobs.put((w, p, k, a, min(STEP, first + count - a)))
    def work():
        while True:
            try: w, p, k, a, n = jobs.get_nowait()
            except queue.Empty: return
            # OCCT's answers stay the same: CACHE=<folder> keeps them.
            keep = os.environ.get("CACHE") and w == "o" and os.path.join(os.environ["CACHE"], f"{k}-{a}-{n}.json")
            if keep and os.path.exists(keep): r = {tuple(x[0]): x[1] for x in json.load(open(keep))}
            else:
                r = run(p, k, a, n)
                if keep: json.dump([[list(x), y] for x, y in r.items()], open(keep, "w"))
            with lock: res[w].update(r)
    t = [threading.Thread(target=work) for _ in range(int(os.environ.get("JOBS", "3")))]
    [x.start() for x in t]; [x.join() for x in t]
    o, m = res["o"], res["m"]
    num = lambda f: None if f is None or f[0] == "-" else [float(x) for x in f[:5]]
    for k in kinds:
        n = {"both": 0, "ours fails": 0, "occt fails": 0, "both fail": 0, "differ": 0}
        tell, to, tm = [], 0, 0
        for key in sorted((x for x in set(o) | set(m) if x[0] == k), key=lambda x: [int(i) for i in x[1].split(".")]):
            a, b = num(o.get(key)), num(m.get(key))
            say = lambda w: tell.append(f"  {w:10} {key[1]:8} occt {' '.join((o.get(key) or ['none'])[:3] + (o.get(key) or ['']*6)[4:])[:110]}  |  ours {' '.join((m.get(key) or ['none'])[:3] + (m.get(key) or ['']*6)[4:])[:150]}")
            if a and b:
                to += a[3]; tm += b[3]
                # OCCT's volume under a turned or lofted spline is off by up to 1 %.
                tol = (1.5e-2 if k in ("revolve", "loft", "sweep") else 2e-4) * max(abs(a[0]), abs(b[0]), 0.05)
                if abs(a[0] - b[0]) > tol: n["differ"] += 1; say("DIFFER")
                elif abs(b[4] - b[0]) > 3e-3 * max(abs(b[0]), 1.0) : n["differ"] += 1; say("MESH")
                elif m[key][5]: n["differ"] += 1; say("NOT VALID")
                else: n["both"] += 1
            elif a: n["ours fails"] += 1; say("OURS")
            elif b: n["occt fails"] += 1; os.environ.get("ALL") and say("OCCT")
            else: n["both fail"] += 1
        print(f"{k:8} " + ", ".join(f"{x} {y}" for x, y in n.items()) + f"   ms: occt {to:.0f}, ours {tm:.0f}")
        for x in tell[: int(os.environ.get("SHOW", "12"))]: print(x)
main()
