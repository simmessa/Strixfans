import os

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from strixfans.backend import Backend
from strixfans.mainwindow import MainWindow

from PySide6.QtWidgets import QApplication

from .fakesysfs import make_fake_sysfs


def _app():
    return QApplication.instance() or QApplication([])


def test_window_smoke(tmp_path):
    app = _app()
    base = make_fake_sysfs(tmp_path / "sys")
    win = MainWindow(backend=Backend(base))
    win.apply_theme(False)
    win.show()
    app.processEvents()
    assert win.pill.text() == "● Driver active"
    assert win.temp_big.text() == "62"
    assert win.rows[1].rpm.text() == "2,450"
    # mode switching updates the stack and writes sysfs
    win._set_mode("fixed")
    app.processEvents()
    assert win.stack.currentIndex() == 1
    assert (base / "fan1" / "mode").read_text().strip() == "fixed"
    win._set_mode("curve")
    assert win.stack.currentIndex() == 2
    # level slider writes
    win.stack.setCurrentIndex(1)
    win._set_level(3)
    assert (base / "fan1" / "level").read_text().strip() == "3"
    # power mode
    win._set_power_mode("performance")
    assert (base / "apu" / "power_mode").read_text().strip() == "performance"
    win.close()


def test_window_dark(tmp_path):
    app = _app()
    base = make_fake_sysfs(tmp_path / "sys")
    win = MainWindow(backend=Backend(base))
    win.apply_theme(True)
    win.show()
    app.processEvents()
    assert win.dark is True
    win.close()