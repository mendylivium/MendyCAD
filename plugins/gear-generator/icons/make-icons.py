#!/usr/bin/env python3
"""Draws the Gear Generator's tile pictures: small shaded 3D gears, PIL only."""
import math, sys, os
from PIL import Image, ImageDraw, ImageFilter

OUT = sys.argv[1]
S = 384          # drawn at, then shrunk to 128
N = 128

TOP = set()

def norm(v):
    l = math.sqrt(sum(c * c for c in v)) or 1.0
    return tuple(c / l for c in v)

def sub(a, b): return (a[0]-b[0], a[1]-b[1], a[2]-b[2])
def cross(a, b): return (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])
def dot(a, b): return a[0]*b[0]+a[1]*b[1]+a[2]*b[2]

def tooth(theta, z, depth=0.18, duty=0.5):
    """1 on a tooth's top land, 0 in the gap, sloped flanks between."""
    f = (theta * z / (2 * math.pi)) % 1.0
    top = duty * 0.55
    flank = (1 - top - (1 - duty) * 0.6) / 2
    a = (1 - top) / 2 - flank
    if f < a or f > 1 - a:
        return 0.0
    if f < a + flank:
        return (f - a) / flank
    if f > 1 - a - flank:
        return (1 - a - f) / flank
    return 1.0

def gear_radius(theta, z, r, h):
    return r - h * 0.55 + h * tooth(theta, z)

def solid(rad_out, rad_in, zs, twist=lambda z: 0.0, scale=lambda z: 1.0, m=360, axis="z"):
    """A body between two star-shaped outlines (outer and inner), swept along z."""
    quads = []
    def P(r, th, zz):
        return (r * math.cos(th), r * math.sin(th), zz)
    ths = [2 * math.pi * i / m for i in range(m + 1)]
    for k in range(len(zs) - 1):
        z0, z1 = zs[k], zs[k + 1]
        for i in range(m):
            a, b = ths[i], ths[i + 1]
            for rad, flip in ((rad_out, False), (rad_in, True)):
                if rad is None: continue
                p = [P(rad(a) * scale(z0), a + twist(z0), z0), P(rad(b) * scale(z0), b + twist(z0), z0),
                     P(rad(b) * scale(z1), b + twist(z1), z1), P(rad(a) * scale(z1), a + twist(z1), z1)]
                quads.append(p[::-1] if flip else p)
    for zz, top in ((zs[0], False), (zs[-1], True)):
        for i in range(m):
            a, b = ths[i], ths[i + 1]
            ri = (lambda t: rad_in(t)) if rad_in else (lambda t: 0.0)
            p = [P(ri(a) * scale(zz), a + twist(zz), zz), P(rad_out(a) * scale(zz), a + twist(zz), zz),
                 P(rad_out(b) * scale(zz), b + twist(zz), zz), P(ri(b) * scale(zz), b + twist(zz), zz)]
            quads.append(p if not top else p[::-1])
            if top: TOP.add(id(quads[-1]))
    return quads

def grid(f, nu, nv, closed_u=True):
    """A surface f(u, v), u and v in 0..1."""
    quads = []
    for i in range(nu):
        for j in range(nv):
            u0, u1, v0, v1 = i / nu, (i + 1) / nu, j / nv, (j + 1) / nv
            quads.append([f(u0, v0), f(u1, v0), f(u1, v1), f(u0, v1)])
    return quads

def render(quads, name, base=(150, 170, 190), yaw=-35, pitch=55, zoom=1.0, accent=None):
    cy, sy = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    cp, sp = math.cos(math.radians(pitch)), math.sin(math.radians(pitch))
    def view(p):
        x, y, z = p
        x, y = x * cy - y * sy, x * sy + y * cy          # about z
        y, z = y * cp - z * sp, y * sp + z * cp          # tilt toward the eye
        return (x, y, z)
    vq = [[view(p) for p in q] for q in quads]
    tops = [id(q) in TOP for q in quads]
    xs = [p[0] for q in vq for p in q]; ys = [p[2] for q in vq for p in q]
    cx, cyy = (max(xs) + min(xs)) / 2, (max(ys) + min(ys)) / 2
    span = max(max(xs) - min(xs), max(ys) - min(ys))
    k = S * 0.84 / span * zoom
    light = norm((-0.45, -0.75, 0.6))
    eye = (0, -1, 0)
    W = S
    zbuf = [float("inf")] * (W * W)
    pix = bytearray(W * W * 4)
    for q in vq:
        n = norm(cross(sub(q[1], q[0]), sub(q[2], q[0])))
        if n == (0.0, 0.0, 0.0):
            n = norm(cross(sub(q[2], q[0]), sub(q[3], q[0])))
        if dot(n, eye) < 0:
            n = (-n[0], -n[1], -n[2])
        diff = max(0.0, dot(n, light))
        h = norm(tuple(a + b for a, b in zip(light, eye)))
        spec = max(0.0, dot(n, h)) ** 28
        shade = 0.38 + 0.62 * diff
        col = bytes(min(255, int(c * shade + 255 * 0.55 * spec)) for c in base) + b"\xff"
        pts = [(S / 2 + (p[0] - cx) * k, S / 2 - (p[2] - cyy) * k, p[1]) for p in q]
        for t in ((pts[0], pts[1], pts[2]), (pts[0], pts[2], pts[3])):
            (x0, y0, d0), (x1, y1, d1), (x2, y2, d2) = t
            area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0)
            if abs(area) < 1e-9:
                continue
            xa, xb = max(0, int(min(x0, x1, x2))), min(W - 1, int(max(x0, x1, x2)) + 1)
            ya, yb = max(0, int(min(y0, y1, y2))), min(W - 1, int(max(y0, y1, y2)) + 1)
            inv = 1.0 / area
            for y in range(ya, yb + 1):
                py = y + 0.5
                for x in range(xa, xb + 1):
                    px = x + 0.5
                    w0 = ((x1 - px) * (y2 - py) - (x2 - px) * (y1 - py)) * inv
                    w1 = ((x2 - px) * (y0 - py) - (x0 - px) * (y2 - py)) * inv
                    w2 = 1.0 - w0 - w1
                    if w0 < -1e-6 or w1 < -1e-6 or w2 < -1e-6:
                        continue
                    d = w0 * d0 + w1 * d1 + w2 * d2
                    i = y * W + x
                    if d < zbuf[i]:
                        zbuf[i] = d
                        pix[i * 4:i * 4 + 4] = col
    img = Image.frombytes("RGBA", (W, W), bytes(pix))
    # a soft shadow under it
    alpha = img.split()[3]
    sh = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    sh.putalpha(alpha.point(lambda a: 70 if a else 0))
    sh = sh.transform((S, S), Image.AFFINE, (1, 0, -10, 0, 1, -16)).filter(ImageFilter.GaussianBlur(12))
    out = Image.alpha_composite(sh, img)
    out = out.resize((N, N), Image.LANCZOS)
    out.save(os.path.join(OUT, name))
    print("wrote", name)

STEEL = (150, 172, 196)
BRASS = (214, 176, 96)
Z, R, H = 18, 1.0, 0.18
bore = lambda t: 0.28
outer = lambda t: gear_radius(t, Z, R, H)

render(solid(outer, bore, [0, 0.35]), "spur.png", STEEL)
zs = [i * 0.5 / 12 for i in range(13)]
render(solid(outer, bore, zs, twist=lambda z: z * 0.45), "helical.png", STEEL)
render(solid(outer, bore, zs + [], twist=lambda z: 0.5 * (0.25 - abs(z - 0.25))), "herringbone.png", STEEL)
ring_in = lambda t: 0.82 + 0.16 * (1 - tooth(t, 24))
render(solid(lambda t: 1.12, ring_in, [0, 0.3], m=480), "internal.png", STEEL)

# rack: a bar with teeth along x
def rack():
    quads = []
    L, Wd, n = 3.0, 0.45, 9
    def prof(x):
        return 0.30 + 0.2 * tooth(2 * math.pi * x / L, n)
    xs = [-L / 2 + L * i / 360 for i in range(361)]
    for i in range(360):
        a, b = xs[i], xs[i + 1]
        ha, hb = prof(a + L / 2), prof(b + L / 2)
        quads.append([(a, 0, ha), (b, 0, hb), (b, Wd, hb), (a, Wd, ha)])           # top
        quads.append([(a, 0, 0), (b, 0, 0), (b, 0, hb), (a, 0, ha)])               # front
        quads.append([(a, Wd, ha), (b, Wd, hb), (b, Wd, 0), (a, Wd, 0)])           # back
        quads.append([(a, Wd, 0), (b, Wd, 0), (b, 0, 0), (a, 0, 0)])               # bottom
    for x, s in ((xs[0], -1), (xs[-1], 1)):
        h = prof(x + L / 2)
        q = [(x, 0, 0), (x, 0, h), (x, Wd, h), (x, Wd, 0)]
        quads.append(q if s < 0 else q[::-1])
    return quads
render(rack(), "rack.png", STEEL, yaw=-20, pitch=40)

# straight bevel: the outline shrinks toward the apex
bz = [i * 0.45 / 6 for i in range(7)]
render(solid(outer, lambda t: 0.25, bz, scale=lambda z: 1 - z * 0.9), "bevel.png", BRASS, pitch=62)

# worm: a thread around a core
def worm():
    L, r0, a, p = 2.6, 0.36, 0.16, 0.5
    def f(u, v):
        th = 2 * math.pi * u
        z = -L / 2 + L * v
        r = r0 + a * tooth(2 * math.pi * ((z - p * th / (2 * math.pi)) / p), 1, duty=0.55)
        return (z, r * math.cos(th), r * math.sin(th))
    q = grid(f, 72, 260)
    for v, s in ((0.0, -1), (1.0, 1)):
        for i in range(72):
            u0, u1 = i / 72, (i + 1) / 72
            c = (-L / 2 + L * v, 0.0, 0.0)
            t = [c, f(u0, v), f(u1, v), c]
            q.append(t if s > 0 else t[::-1])
    # flip so normals face out (grid winds the other way)
    return [x[::-1] for x in q[:72 * 260]] + q[72 * 260:]
render(worm(), "worm.png", STEEL, yaw=-25, pitch=30)

# worm wheel: helical with a hollow throat
wz = [i * 0.4 / 12 for i in range(13)]
render(solid(outer, bore, wz, twist=lambda z: z * 0.35,
             scale=lambda z: 1 - 0.10 * math.cos(math.pi * (z / 0.4 - 0.5))), "worm-wheel.png", BRASS)

# the plugin's own picture: two gears meshing
big = solid(outer, bore, [0, 0.3])
Zs = 11; Rs = R * Zs / Z
small_outer = lambda t: gear_radius(t + math.pi / Zs, Zs, Rs, H)
small = [[(x + R + Rs - 0.02, y, z) for x, y, z in q] for q in solid(small_outer, lambda t: 0.16, [0, 0.3])]
render(big + small, "gear-generator.png", STEEL)
