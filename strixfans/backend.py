"""Read/write access to the ec_su_axb35 sysfs interface.

Layout (see https://github.com/cmetz/ec-su_axb35-linux):

    <base>/temp1/{temp,min,max}          CPU temperature in °C
    <base>/fan{1,2,3}/rpm                current speed (RO)
    <base>/fan{1,2,3}/mode               auto | fixed | curve
    <base>/fan{1,2,3}/level              0..5  (0=0%, 5=100%, 20% steps)
    <base>/fan{1,2,3}/rampup_curve       5 °C thresholds for levels 1..5
    <base>/fan{1,2,3}/rampdown_curve     5 °C thresholds for levels 1..5
    <base>/apu/power_mode                quiet | balanced | performance
"""
from __future__ import annotations

import os
import threading
from dataclasses import dataclass, field
from pathlib import Path

DEFAULT_BASE = Path("/sys/class/ec_su_axb35")
FANS = (1, 2, 3)
FAN_NAMES = {1: "CPU Fan 1", 2: "CPU Fan 2", 3: "System Fan"}
MODES = ("auto", "fixed", "curve")
POWER_MODES = ("quiet", "balanced", "performance")
LEVEL_PCT = (0, 20, 40, 60, 80, 100)
CURVE_LO, CURVE_HI = 30, 100
CURVE_WRITE_DELAY = 0.4  # seconds, coalesces rapid drags


class SysfsError(RuntimeError):
    pass


@dataclass
class FanState:
    rpm: int = 0
    mode: str = "auto"
    level: int = 0
    rampup: list = field(default_factory=lambda: [60, 70, 83, 95, 97])
    rampdown: list = field(default_factory=lambda: [40, 50, 80, 94, 96])


@dataclass
class Snapshot:
    temp: int = 0
    temp_min: int = 0
    temp_max: int = 0
    power_mode: str = "balanced"
    fans: dict = field(default_factory=dict)


def parse_curve(text: str) -> list:
    vals = [int(x) for x in text.replace("\n", " ").split(",") if x.strip()]
    if len(vals) != 5:
        raise SysfsError(f"curve must have 5 values, got {len(vals)}: {text!r}")
    return vals


def format_curve(vals) -> str:
    return ",".join(str(int(v)) for v in vals)


def constrain_curve(vals, lo: int = CURVE_LO, hi: int = CURVE_HI) -> list:
    """Clamp to [lo, hi] and force strictly increasing thresholds."""
    v = [min(max(int(x), lo), hi) for x in vals]
    for i in range(1, len(v)):
        v[i] = max(v[i], v[i - 1] + 1)
    for i in range(len(v) - 2, -1, -1):
        v[i] = min(v[i], v[i + 1] - 1)
    return v


class Backend:
    def __init__(self, base: Path | str | None = None):
        self.base = Path(base or os.environ.get("STRIXFANS_SYSFS") or DEFAULT_BASE)
        self._curve_gen: dict = {}
        self._curve_timers: dict = {}
        self._lock = threading.Lock()

    # ---------- existence ----------
    @property
    def available(self) -> bool:
        return self.base.is_dir()

    def _p(self, *parts) -> Path:
        return self.base.joinpath(*parts)

    def _read(self, *parts) -> str:
        try:
            return self._p(*parts).read_text().strip()
        except OSError as e:
            raise SysfsError(f"cannot read {self._p(*parts)}: {e}") from e

    def _write(self, value, *parts) -> None:
        try:
            self._p(*parts).write_text(str(value))
        except OSError as e:
            raise SysfsError(f"cannot write {self._p(*parts)}: {e}") from e

    # ---------- reads ----------
    def snapshot(self) -> Snapshot:
        snap = Snapshot(
            temp=int(self._read("temp1", "temp")),
            temp_min=int(self._read("temp1", "min")),
            temp_max=int(self._read("temp1", "max")),
            power_mode=self._read("apu", "power_mode"),
        )
        for f in FANS:
            st = FanState(
                rpm=int(self._read(f"fan{f}", "rpm")),
                mode=self._read(f"fan{f}", "mode"),
                level=int(self._read(f"fan{f}", "level")),
            )
            snap.fans[f] = st
        return snap

    def read_curve(self, fan: int, which: str) -> list:
        return parse_curve(self._read(f"fan{fan}", f"{which}_curve"))

    # ---------- writes ----------
    def set_power_mode(self, mode: str) -> None:
        if mode not in POWER_MODES:
            raise SysfsError(f"bad power mode {mode!r}")
        self._write(mode, "apu", "power_mode")

    def set_mode(self, fan: int, mode: str) -> None:
        if mode not in MODES:
            raise SysfsError(f"bad fan mode {mode!r}")
        self._write(mode, f"fan{fan}", "mode")

    def set_level(self, fan: int, level: int) -> None:
        if not 0 <= level <= 5:
            raise SysfsError(f"bad fan level {level!r}")
        self._write(level, f"fan{fan}", "level")

    def set_curve(self, fan: int, which: str, vals, lo: int = CURVE_LO) -> None:
        if which not in ("rampup", "rampdown"):
            raise SysfsError(f"bad curve {which!r}")
        self._write(format_curve(constrain_curve(vals, lo=lo)), f"fan{fan}", f"{which}_curve")

    def schedule_curve(self, fan: int, which: str, vals) -> None:
        """Coalesce rapid edits: only the last write within the delay lands."""
        key = (fan, which)
        with self._lock:
            self._curve_pending = getattr(self, "_curve_pending", {})
            self._curve_pending[key] = constrain_curve(vals)
            gen = self._curve_gen.get(key, 0) + 1
            self._curve_gen[key] = gen
            old = self._curve_timers.get(key)
            if old:
                old.cancel()
            timer = threading.Timer(CURVE_WRITE_DELAY, self._do_curve, args=(key, gen))
            timer.daemon = True
            self._curve_timers[key] = timer
            timer.start()

    def flush_curves(self) -> None:
        """Write any pending (debounced) curve edits immediately."""
        with self._lock:
            items = list(getattr(self, "_curve_pending", {}).items())
            self._curve_pending = {}
            for key, gen in self._curve_gen.items():
                self._curve_gen[key] = gen + 1  # invalidate running timers
            for t in self._curve_timers.values():
                t.cancel()
        for (fan, which), vals in items:
            self.set_curve(fan, which, vals)

    def _do_curve(self, key, gen: int) -> None:
        with self._lock:
            if self._curve_gen.get(key) != gen:
                return
            vals = self._curve_pending.pop(key, None)
        if vals is None:
            return
        fan, which = key
        self.set_curve(fan, which, vals)