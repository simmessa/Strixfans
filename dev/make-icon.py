#!/usr/bin/env python3
"""Generate assets/icon.png: a stylized PC fan with a halo on top,
transparent background. 512x512 RGBA. Re-run after tweaks:
    python3 dev/make-icon.py
"""
import math
import os

from PIL import Image, ImageDraw

SIZE = 512
CX, CY = 256, 294          # fan centre
R = 204                    # fan rim radius
HUB = 56                   # hub radius
BLADES = 7

ACCENT = (84, 87, 214, 255)     # app indigo
ACCENT_DARK = (63, 66, 173, 255)
HALO = (247, 144, 9, 255)       # app amber


def bez(p0, p1, p2, steps=28):
    out = []
    for i in range(steps + 1):
        t = i / steps
        x = (1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t ** 2 * p2[0]
        y = (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t ** 2 * p2[1]
        out.append((x, y))
    return out


def polar(r, deg, cx=CX, cy=CY):
    a = math.radians(deg)
    return (cx + r * math.cos(a), cy + r * math.sin(a))


def main():
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    # ---- fan rim
    d.ellipse([CX - R, CY - R, CX + R, CY + R], outline=ACCENT, width=16)

    # ---- blades: curved petals from hub to rim, rotational symmetry
    for k in range(BLADES):
        a0 = k * 360.0 / BLADES
        p_hub = polar(HUB - 6, a0)
        p_rim = polar(R - 10, a0 + 52)
        c_out = polar(R - 10, a0 + 6)     # leading edge bows outward
        c_in = polar(HUB + 26, a0 + 62)   # trailing edge hugs the hub
        edge1 = bez(p_hub, c_out, p_rim)
        edge2 = bez(p_rim, c_in, p_hub)
        col = ACCENT if k % 2 == 0 else ACCENT_DARK
        d.polygon(edge1 + list(reversed(edge2)), fill=col)

    # ---- hub
    d.ellipse([CX - HUB, CY - HUB, CX + HUB, CY + HUB], fill=ACCENT)
    d.ellipse([CX - 20, CY - 20, CX + 20, CY + 20], fill=(255, 255, 255, 255))

    # ---- halo: simple ellipse superimposed on the fan top
    hrx, hry = 165, 56
    hy = 98
    d.ellipse([CX - hrx, hy - hry, CX + hrx, hy + hry], outline=HALO, width=12)

    assets = os.path.normpath(os.path.join(os.path.dirname(__file__), "..", "assets"))
    img.save(os.path.join(assets, "icon.png"))
    # raw RGBA for the tray icon (tray-icon crate takes raw pixels)
    tray = img.resize((64, 64), Image.LANCZOS)
    with open(os.path.join(assets, "tray.rgba"), "wb") as f:
        f.write(tray.tobytes())
    print("wrote", assets, "icon.png + tray.rgba")


if __name__ == "__main__":
    main()