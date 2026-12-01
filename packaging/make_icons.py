#!/usr/bin/env python3
"""Make the application icons from crates/app/assets/home_logo.png (needs Pillow)."""
import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "crates/app/assets"
ICONS = ROOT / "packaging/linux/icons"


def draw(size):
    """The logo on a light rounded tile, so it shows on dark panels too."""
    big = max(size * 4, 512)
    tile = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    inset = 0 if size <= 24 else big * 4 // 100
    box = (inset, inset, big - 1 - inset, big - 1 - inset)
    d = ImageDraw.Draw(tile)
    d.rounded_rectangle(box, big * 18 // 100, fill=(244, 244, 245, 255), outline=(196, 197, 200, 255), width=max(1, big // 100))
    logo = Image.open(ASSETS / "home_logo.png").convert("RGBA")
    w = big * (78 if size <= 24 else 66) // 100
    h = round(w * logo.height / logo.width)
    logo = logo.convert("RGBa").resize((w, h), Image.LANCZOS).convert("RGBA")
    tile.alpha_composite(logo, ((big - w) // 2, (big - h) // 2))
    return tile.convert("RGBa").resize((size, size), Image.LANCZOS).convert("RGBA")


def dib(img):
    n = img.width
    rows = [img.crop((0, y, n, y + 1)).tobytes("raw", "BGRA") for y in reversed(range(n))]
    alpha = img.getchannel("A").load()
    stride = (n + 31) // 32 * 4
    mask = bytearray(stride * n)
    for y in range(n):
        for x in range(n):
            if alpha[x, n - 1 - y] == 0:
                mask[y * stride + x // 8] |= 0x80 >> (x % 8)
    head = struct.pack("<IiiHHIIiiII", 40, n, n * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    return head + b"".join(rows) + bytes(mask)


def png(img):
    out = io.BytesIO()
    img.save(out, "PNG", optimize=True)
    return out.getvalue()


def resource(kind, name, data):
    head = struct.pack("<IIHHHHIHHII", len(data), 32, 0xFFFF, kind, 0xFFFF, name, 0, 0x1010, 0x409, 0, 0)
    return head + data + b"\0" * (-len(data) % 4)


def main():
    ICONS.mkdir(parents=True, exist_ok=True)
    for size in (16, 24, 32, 48, 64, 128, 256, 512):
        draw(size).save(ICONS / f"{size}.png", optimize=True)
    draw(256).save(ASSETS / "icon.png", optimize=True)
    # For the Windows installer.
    draw(256).save(ROOT / "packaging/windows/mendy-cad.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
    # A compiled Windows resource: the linker takes it as it is.
    res = struct.pack("<IIHHHHIHHII", 0, 32, 0xFFFF, 0, 0xFFFF, 0, 0, 0, 0, 0, 0)
    sizes = (16, 20, 24, 32, 40, 48, 64, 128, 256)
    group = struct.pack("<HHH", 0, 1, len(sizes))
    for i, size in enumerate(sizes, 1):
        data = png(draw(size)) if size == 256 else dib(draw(size))
        res += resource(3, i, data)
        group += struct.pack("<BBBBHHIH", size % 256, size % 256, 0, 0, 1, 32, len(data), i)
    res += resource(14, 1, group)
    (ASSETS / "icon.res").write_bytes(res)


main()
