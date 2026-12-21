"""Helper that builds a fake /sys/class/ec_su_axb35 tree for tests."""
from __future__ import annotations

import time
from pathlib import Path

CURVES = {
    1: ("60,70,83,95,97", "40,50,80,94,96"),
    2: ("60,70,83,95,97", "40,50,80,94,96"),
    3: ("20,60,83,95,97", "0,50,80,94,96"),
}


def make_fake_sysfs(base: Path, temp: int = 62) -> Path:
    base.mkdir(parents=True, exist_ok=True)
    (base / "temp1").mkdir()
    (base / "temp1" / "temp").write_text(f"{temp}\n")
    (base / "temp1" / "min").write_text("38\n")
    (base / "temp1" / "max").write_text("84\n")
    (base / "apu").mkdir()
    (base / "apu" / "power_mode").write_text("balanced\n")
    for f, (up, down) in CURVES.items():
        d = base / f"fan{f}"
        d.mkdir()
        (d / "rpm").write_text(f"{ {1: 2450, 2: 2380, 3: 1120}[f] }\n")
        (d / "mode").write_text("auto\n" if f == 3 else "curve\n")
        (d / "level").write_text("1\n")
        (d / "rampup_curve").write_text(up + "\n")
        (d / "rampdown_curve").write_text(down + "\n")
    (base / "fan2" / "rpm").write_text("2380\n")
    (base / "fan3" / "rpm").write_text("1120\n")
    return base


def bump_temp(base: Path, temp: int):
    (base / "temp1" / "temp").write_text(f"{temp}\n")
    time.sleep(0.01)