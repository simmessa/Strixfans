"""Entry point: relaunch via pkexec (graphical sudo) when not root, then run."""
from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path

PASS_THROUGH = (
    "DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR",
    "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "STRIXFANS_SYSFS",
    "QT_QPA_PLATFORM", "QT_QPA_PLATFORMTHEME",
)


def _relaunch_args() -> list:
    repo_root = Path(__file__).resolve().parent.parent
    wrapper = repo_root / "bin" / "strix-fans"
    if wrapper.exists():
        return [str(wrapper)]
    return [sys.executable, "-m", "strixfans"]


def relaunch_root() -> None:
    if os.geteuid() == 0:
        return
    if os.environ.get("STRIXFANS_NO_PKEXEC"):
        sys.exit("Strix Fans needs root to write the EC sysfs; run: sudo strix-fans")
    try:
        env = {k: v for k, v in os.environ.items() if k in PASS_THROUGH}
        env["STRIXFANS_NO_PKEXEC"] = "1"          # loop guard for the child
        env["STRIXFANS_USER_HOME"] = os.path.expanduser("~")
        subprocess.run(["pkexec", *_relaunch_args()], env=env, check=False)
    except FileNotFoundError:
        sys.exit("pkexec not found; run Strix Fans with: sudo strix-fans")
    sys.exit(0)


def main() -> None:
    relaunch_root()

    from PySide6.QtCore import QSettings
    from PySide6.QtWidgets import QApplication

    from .mainwindow import MainWindow

    app = QApplication(sys.argv)
    app.setApplicationName("Strix Fans")
    app.setOrganizationName("StrixFans")

    dark = QSettings("StrixFans", "StrixFans").value("dark", False, type=bool)
    win = MainWindow(dark=dark)
    win.apply_theme(dark)
    win.show()
    sys.exit(app.exec())


if __name__ == "__main__":
    main()