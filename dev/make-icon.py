#!/usr/bin/env python3
"""Generate the Strix Fans assets: assets/icon.png (indigo fan with halo,
512x512 RGBA transparent) plus one raw-RGBA 64x64 tray icon per power
state - green fan for quiet, yellow for balanced, red for performance.
Re-run after tweaks:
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

# tray icon fan colours per power state: (main blade, darker blade)
POWER_COLORS = {
    "quiet": ((34, 160, 84, 255), (22, 118, 62, 255)),
    "balanced": ((235, 166, 20, 255), (192, 128, 8, 255)),
    "performance": ((214, 48, 49, 255), (166, 30, 30, 255)),
}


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


def render(main, dark):
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    # ---- fan rim
    d.ellipse([CX - R, CY - R, CX + R, CY + R], outline=main, width=16)

    # ---- blades: curved petals from hub to rim, rotational symmetry
    for k in range(BLADES):
        a0 = k * 360.0 / BLADES
        p_hub = polar(HUB - 6, a0)
        p_rim = polar(R - 10, a0 + 52)
        c_out = polar(R - 10, a0 + 6)     # leading edge bows outward
        c_in = polar(HUB + 26, a0 + 62)   # trailing edge hugs the hub
        edge1 = bez(p_hub, c_out, p_rim)
        edge2 = bez(p_rim, c_in, p_hub)
        col = main if k % 2 == 0 else dark
        d.polygon(edge1 + list(reversed(edge2)), fill=col)

    # ---- hub
    d.ellipse([CX - HUB, CY - HUB, CX + HUB, CY + HUB], fill=main)
    d.ellipse([CX - 20, CY - 20, CX + 20, CY + 20], fill=(255, 255, 255, 255))

    # ---- halo: simple ellipse superimposed on the fan top
    hrx, hry = 165, 56
    hy = 98
    d.ellipse([CX - hrx, hy - hry, CX + hrx, hy + hry], outline=HALO, width=12)
    return img


def main():
    assets = os.path.normpath(os.path.join(os.path.dirname(__file__), "..", "assets"))
    render(ACCENT, ACCENT_DARK).save(os.path.join(assets, "icon.png"))
    # raw RGBA tray icons, one per power state (tray-icon takes raw pixels)
    for state, (main_col, dark_col) in POWER_COLORS.items():
        tray = render(main_col, dark_col).resize((64, 64), Image.LANCZOS)
        with open(os.path.join(assets, f"tray-{state}.rgba"), "wb") as f:
            f.write(tray.tobytes())
    print("wrote", assets, "icon.png + tray-{quiet,balanced,performance}.rgba")


if __name__ == "__main__":
    main()