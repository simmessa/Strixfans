"""Install/remove the XDG autostart entry (launch at login/boot).

The app relaunches itself via pkexec when not root (see __main__), so the
autostart entry can be a plain user session entry.
"""
from __future__ import annotations

import os
import pwd
import sys
from pathlib import Path

DESKTOP_NAME = "strix-fans.desktop"

TEMPLATE = """[Desktop Entry]
Type=Application
Name=Strix Fans
GenericName=Fan Control
Comment=Fan, curve and power-mode control for ec_su_axb35
Exec={exec}
Terminal=false
X-GNOME-Autostart-enabled=true
"""


def invoker_home() -> Path:
    """Home of the user who started the app (it may run as root via pkexec)."""
    env = os.environ.get("STRIXFANS_USER_HOME")
    if env:
        return Path(env)
    sudo_user = os.environ.get("SUDO_USER") or os.environ.get("PKEXEC_UID_USER")
    if sudo_user:
        try:
            return Path(pwd.getpwnam(sudo_user).pw_dir)
        except KeyError:
            pass
    return Path.home()


def launcher_command() -> str:
    """Command the .desktop entry should run."""
    appimage = os.environ.get("APPIMAGE")
    if appimage:
        return f'"{appimage}"'
    wrapper = Path("/usr/local/bin/strix-fans")
    if wrapper.exists():
        return str(wrapper)
    repo_wrapper = Path(__file__).resolve().parent.parent / "bin" / "strix-fans"
    if repo_wrapper.exists():
        return f'"{repo_wrapper}"'
    return f'"{sys.executable}" -m strixfans'


class Autostart:
    def __init__(self, home: Path | None = None):
        self.dir = Path(home or invoker_home()) / ".config" / "autostart"
        self.path = self.dir / DESKTOP_NAME

    def is_installed(self) -> bool:
        return self.path.exists()

    def install(self) -> Path:
        self.dir.mkdir(parents=True, exist_ok=True)
        self.path.write_text(TEMPLATE.format(exec=launcher_command()))
        return self.path

    def remove(self) -> bool:
        if self.path.exists():
            self.path.unlink()
            return True
        return False