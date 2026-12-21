import time

from strixfans.backend import (
    Backend, SysfsError, constrain_curve, format_curve, parse_curve,
)

from .fakesysfs import bump_temp, make_fake_sysfs


def test_parse_and_format(tmp_path):
    assert parse_curve("60,70,83,95,97") == [60, 70, 83, 95, 97]
    assert format_curve([60, 70, 83, 95, 97]) == "60,70,83,95,97"
    try:
        parse_curve("60,70")
        assert False
    except SysfsError:
        pass


def test_constrain_curve_monotonic():
    out = constrain_curve([95, 10, 10, 10, 10])
    assert out == sorted(set(out))
    assert all(b - a >= 1 for a, b in zip(out, out[1:]))
    assert constrain_curve([0, 1, 2, 3, 200]) == [30, 31, 32, 33, 100]


def test_snapshot(tmp_path):
    base = make_fake_sysfs(tmp_path / "sys")
    snap = Backend(base).snapshot()
    assert snap.temp == 62 and snap.temp_min == 38 and snap.temp_max == 84
    assert snap.power_mode == "balanced"
    assert snap.fans[1].rpm == 2450 and snap.fans[1].mode == "curve"
    assert snap.fans[3].mode == "auto"


def test_writes(tmp_path):
    base = make_fake_sysfs(tmp_path / "sys")
    b = Backend(base)
    b.set_mode(1, "fixed")
    assert (base / "fan1" / "mode").read_text().strip() == "fixed"
    b.set_level(2, 4)
    assert (base / "fan2" / "level").read_text().strip() == "4"
    b.set_curve(1, "rampup", [55, 65, 75, 85, 95])
    assert (base / "fan1" / "rampup_curve").read_text().strip() == "55,65,75,85,95"
    b.set_power_mode("quiet")
    assert (base / "apu" / "power_mode").read_text().strip() == "quiet"
    try:
        b.set_power_mode("turbo")
        assert False
    except SysfsError:
        pass


def test_schedule_curve_coalesces(tmp_path):
    base = make_fake_sysfs(tmp_path / "sys")
    b = Backend(base)
    b.schedule_curve(1, "rampup", [61, 71, 81, 91, 96])
    b.schedule_curve(1, "rampup", [62, 72, 82, 92, 97])
    time.sleep(0.8)
    assert (base / "fan1" / "rampup_curve").read_text().strip() == "62,72,82,92,97"


def test_flush_curves(tmp_path):
    base = make_fake_sysfs(tmp_path / "sys")
    b = Backend(base)
    b.schedule_curve(1, "rampdown", [41, 51, 81, 93, 95])
    b.flush_curves()
    assert (base / "fan1" / "rampdown_curve").read_text().strip() == "41,51,81,93,95"


def test_snapshot_missing_driver(tmp_path):
    try:
        Backend(tmp_path / "nope").snapshot()
        assert False
    except SysfsError:
        pass


def test_bump(tmp_path):
    base = make_fake_sysfs(tmp_path / "sys")
    bump_temp(base, 70)
    assert Backend(base).snapshot().temp == 70