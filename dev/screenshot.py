"""Render the real Qt UI offscreen against a fake sysfs for visual checks.

Usage: .venv/bin/python dev/screenshot.py [light|dark] [curve|fixed|auto] [out.png]
"""
from __future__ import annotations

import os
import sys
from pathlib import Path

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from PySide6.QtWidgets import QApplication

from strixfans.backend import Backend
from strixfans.mainwindow import MainWindow
from tests.fakesysfs import bump_temp, make_fake_sysfs


def main() -> None:
    theme = sys.argv[1] if len(sys.argv) > 1 else "light"
    view = sys.argv[2] if len(sys.argv) > 2 else "curve"
    out = Path(sys.argv[3]) if len(sys.argv) > 3 else Path(f"dev/shots/{theme}-{view}.png")

    import tempfile
    tmp = Path(tempfile.mkdtemp())
    base = make_fake_sysfs(tmp / "sys")

    app = QApplication([])
    win = MainWindow(backend=Backend(base), dark=(theme == "dark"))
    win.apply_theme(theme == "dark")
    win.resize(1160, 740)
    win.show()
    app.processEvents()

    # seed some temperature history so the sparkline has data
    for t in (44, 47, 46, 51, 55, 53, 58, 61, 60, 64, 66, 63, 62):
        bump_temp(base, t)
        win.poll()
        app.processEvents()

    if view != "curve":
        win._set_mode(view)
        win.poll()
        app.processEvents()

    out.parent.mkdir(parents=True, exist_ok=True)
    win.grab().save(str(out))
    print(out)
    sys.stdout.flush()
    os._exit(0)  # offscreen teardown segfaults on Py3.14; we're done anyway


if __name__ == "__main__":
    main()