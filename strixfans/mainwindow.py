"""Main window — mirrors the approved mockups (sidebar + fan detail + footer)."""
from __future__ import annotations

from pathlib import Path

from PySide6.QtCore import QPointF, Qt, QTimer, Signal
from PySide6.QtGui import QColor, QPainter, QPen
from PySide6.QtWidgets import (
    QComboBox, QFileDialog, QFrame, QHBoxLayout, QLabel, QMainWindow,
    QMenu, QMessageBox, QPushButton, QSlider, QStackedWidget, QVBoxLayout,
    QWidget,
)

from . import __version__
from .autostart import Autostart
from .backend import (
    FANS, FAN_NAMES, LEVEL_PCT, MODES, POWER_MODES, Snapshot, SysfsError,
    Backend,
)
from .curvewidget import CurveWidget
from .profile import load_profile, save_profile
from .theme import palette, qss

POWER_DESC = {
    "quiet": "Quiet — reduced TDP for the lowest noise floor.",
    "balanced": "Balanced — full 55 W sustained TDP with a moderate acoustic target.",
    "performance": "Performance — highest sustained power, fans favour cooling over noise.",
}


class FanIcon(QWidget):
    """Tiny three-blade fan glyph."""

    def __init__(self, parent=None):
        super().__init__(parent)
        self.setFixedSize(30, 30)
        self._color = "#6b7280"

    def set_color(self, color: str):
        self._color = color
        self.update()

    def paintEvent(self, _ev):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        pen = QPen(QColor(self._color), 1.8)
        p.setPen(pen)
        p.translate(15, 15)
        for i in range(3):
            p.save()
            p.rotate(i * 120)
            p.drawArc(-7, -7, 14, 14, 20 * 16, 100 * 16)
            p.restore()
        p.setBrush(QColor(self._color))
        p.setPen(Qt.NoPen)
        p.drawEllipse(-2, -2, 4, 4)


class Sparkline(QWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setFixedHeight(44)
        self._data: list = []
        self._dark = False

    def set_dark(self, dark: bool):
        self._dark = dark
        self.update()

    def set_data(self, data):
        self._data = list(data)[-64:]
        self.update()

    def paintEvent(self, _ev):
        if len(self._data) < 2:
            return
        c = palette(self._dark)
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        w, h = self.width(), self.height()
        lo, hi = min(self._data), max(self._data)
        span = max(hi - lo, 1)
        pts = []
        for i, v in enumerate(self._data):
            x = 3 + i * (w - 6) / (len(self._data) - 1)
            y = h - 5 - (v - lo) / span * (h - 10)
            pts.append((x, y))
        from PySide6.QtGui import QPolygonF
        p.setPen(QPen(QColor(c["accent"]), 2))
        p.drawPolyline(QPolygonF([QPointF(x, y) for x, y in pts]))
        p.setBrush(QColor(c["accent"]))
        p.setPen(Qt.NoPen)
        p.drawEllipse(pts[-1][0] - 2.5, pts[-1][1] - 2.5, 5, 5)


class Seg(QFrame):
    """Segmented control (Quiet/Balanced/…, Auto/Fixed/Curve)."""

    changed = Signal(str)

    def __init__(self, options, parent=None, min_w=0):
        super().__init__(parent)
        self.setObjectName("SegWrap")
        lay = QHBoxLayout(self)
        lay.setContentsMargins(3, 3, 3, 3)
        lay.setSpacing(3)
        self._buttons = {}
        self._value = None
        self._block = False
        for opt in options:
            b = QPushButton(opt.capitalize())
            b.setObjectName("Seg")
            b.setCheckable(True)
            b.setCursor(Qt.PointingHandCursor)
            b.clicked.connect(lambda _c, o=opt: self._pick(o))
            lay.addWidget(b)
            self._buttons[opt] = b
        if min_w:
            self.setMinimumWidth(min_w)

    def _pick(self, opt):
        if self._block or opt == self._value:
            return
        self._value = opt
        self._block = True
        for o, b in self._buttons.items():
            b.setChecked(o == opt)
        self._block = False
        self.changed.emit(opt)

    def set_value(self, opt):
        self._pick(opt)

    def set_value_silent(self, opt):
        self._value = opt
        self._block = True
        for o, b in self._buttons.items():
            b.setChecked(o == opt)
        self._block = False

    def value(self):
        return self._value


class FanRow(QFrame):
    clicked = Signal(int)

    def __init__(self, fan: int, parent=None):
        super().__init__(parent)
        self.fan = fan
        self.setObjectName("Row")
        self.setCursor(Qt.PointingHandCursor)
        lay = QHBoxLayout(self)
        lay.setContentsMargins(10, 8, 10, 8)
        lay.setSpacing(10)
        self.icon = FanIcon()
        lay.addWidget(self.icon)
        col = QVBoxLayout()
        col.setSpacing(1)
        self.nm = QLabel(FAN_NAMES[fan])
        self.nm.setObjectName("Title")
        self.nm.setStyleSheet("font-size:13px;")
        self.sub = QLabel(f"fan{fan}")
        self.sub.setObjectName("Faint")
        col.addWidget(self.nm)
        col.addWidget(self.sub)
        lay.addLayout(col)
        lay.addStretch()
        self.rpm = QLabel("----")
        self.rpm.setObjectName("RpmBig")
        self.rpm.setStyleSheet("font-size:13px;")
        self.rpm.setAlignment(Qt.AlignRight)
        u = QLabel("RPM")
        u.setObjectName("Faint")
        u.setAlignment(Qt.AlignRight)
        rc = QVBoxLayout()
        rc.setSpacing(0)
        rc.addWidget(self.rpm)
        rc.addWidget(u)
        lay.addLayout(rc)
        self.badge = QLabel("")
        self.badge.setObjectName("Badge")
        lay.addWidget(self.badge)

    def set_selected(self, sel: bool):
        self.setProperty("selected", sel)
        self.style().unpolish(self)
        self.style().polish(self)
        self.icon.set_color("#5457d6" if sel else "#6b7280")

    def set_rpm(self, rpm: int):
        self.rpm.setText(f"{rpm:,}")

    def set_mode(self, mode: str):
        self.badge.setText(mode.capitalize())
        self.badge.setProperty("mode", mode)
        self.badge.style().unpolish(self.badge)
        self.badge.style().polish(self.badge)


def _card(head: str | None = None) -> tuple:
    card = QFrame()
    card.setObjectName("Card")
    outer = QVBoxLayout(card)
    outer.setContentsMargins(16, 12, 16, 14)
    outer.setSpacing(8)
    if head:
        h = QLabel(head.upper())
        h.setObjectName("CardHead")
        outer.addWidget(h)
    return card, outer


class MainWindow(QMainWindow):
    def __init__(self, backend: Backend | None = None, dark: bool = False):
        super().__init__()
        self.backend = backend or Backend()
        self.dark = dark
        self.autostart = Autostart()
        self.selected = 1
        self.history: list = []
        self._snap: Snapshot | None = None
        self.setWindowTitle(f"Strix Fans {__version__}")
        self.resize(1160, 740)

        root = QWidget()
        root.setObjectName("Root")
        self.setCentralWidget(root)
        v = QVBoxLayout(root)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(0)
        v.addWidget(self._build_header())
        body = QHBoxLayout()
        body.setSpacing(0)
        body.addWidget(self._build_sidebar())
        body.addLayout(self._build_main(), 1)
        v.addLayout(body, 1)
        v.addWidget(self._build_footer())

        self.timer = QTimer(self)
        self.timer.timeout.connect(self.poll)
        self._set_interval(1000)
        self.poll()

    # ---------------- header ----------------
    def _build_header(self) -> QFrame:
        h = QFrame()
        h.setObjectName("Header")
        lay = QHBoxLayout(h)
        lay.setContentsMargins(20, 12, 20, 12)
        lay.setSpacing(12)
        logo = QLabel("S")
        logo.setObjectName("Logo")
        logo.setFixedSize(28, 28)
        logo.setAlignment(Qt.AlignCenter)
        lay.addWidget(logo)
        t = QVBoxLayout()
        t.setSpacing(0)
        title = QLabel("Strix Fans")
        title.setObjectName("Title")
        sub = QLabel("ec_su_axb35 · Sixunited AXB35-02")
        sub.setObjectName("Subtitle")
        t.addWidget(title)
        t.addWidget(sub)
        lay.addLayout(t)
        lay.addStretch()
        self.pill = QLabel("…")
        self.pill.setObjectName("Pill")
        lay.addWidget(self.pill)
        self.theme_btn = QPushButton("☾")
        self.theme_btn.setObjectName("Icon")
        self.theme_btn.setFixedSize(32, 32)
        self.theme_btn.setCursor(Qt.PointingHandCursor)
        self.theme_btn.clicked.connect(self.toggle_theme)
        lay.addWidget(self.theme_btn)
        gear = QPushButton("⚙")
        gear.setObjectName("Icon")
        gear.setFixedSize(32, 32)
        gear.setCursor(Qt.PointingHandCursor)
        gear.clicked.connect(self._show_menu)
        lay.addWidget(gear)
        return h

    def _show_menu(self):
        m = QMenu(self)
        act = m.addAction("Launch at login")
        act.setCheckable(True)
        act.setChecked(self.autostart.is_installed())
        act.toggled.connect(self._toggle_autostart)
        m.addSeparator()
        m.addAction(f"Strix Fans {__version__}").setEnabled(False)
        m.exec(self.gear_btn_pos())

    def gear_btn_pos(self):
        return self.theme_btn.mapToGlobal(self.theme_btn.rect().bottomRight())

    def _toggle_autostart(self, on: bool):
        try:
            if on:
                self.autostart.install()
                self._toast("Added to startup applications")
            else:
                self.autostart.remove()
                self._toast("Removed from startup applications")
        except OSError as e:
            QMessageBox.warning(self, "Strix Fans", f"Could not change autostart:\n{e}")

    # ---------------- sidebar ----------------
    def _build_sidebar(self) -> QWidget:
        side = QWidget()
        side.setFixedWidth(292)
        v = QVBoxLayout(side)
        v.setContentsMargins(16, 16, 12, 16)
        v.setSpacing(14)

        # temperature card
        card, lay = _card()
        row = QHBoxLayout()
        self.temp_big = QLabel("--")
        self.temp_big.setObjectName("Big")
        unit = QLabel("°C")
        unit.setObjectName("Unit")
        row.addWidget(self.temp_big)
        row.addWidget(unit)
        row.addStretch()
        self.temp_mm = QLabel("")
        self.temp_mm.setObjectName("Muted")
        row.addWidget(self.temp_mm)
        lay.addLayout(row)
        cap = QLabel("CPU temperature (temp1)")
        cap.setObjectName("Muted")
        lay.addWidget(cap)
        self.spark = Sparkline()
        lay.addWidget(self.spark)
        v.addWidget(card)

        # power mode card
        card, lay = _card("APU power mode")
        self.power_seg = Seg(POWER_MODES, min_w=250)
        self.power_seg.changed.connect(self._set_power_mode)
        lay.addWidget(self.power_seg)
        self.power_desc = QLabel("")
        self.power_desc.setObjectName("Muted")
        self.power_desc.setWordWrap(True)
        lay.addWidget(self.power_desc)
        v.addWidget(card)

        # fan list card
        card, lay = _card("Fans")
        lay.setContentsMargins(10, 6, 10, 10)
        self.rows = {}
        for f in FANS:
            r = FanRow(f)
            r.clicked.connect(self._select_fan)
            lay.addWidget(r)
            self.rows[f] = r
        v.addWidget(card, 1)
        return side

    # ---------------- main ----------------
    def _build_main(self) -> QHBoxLayout:
        wrap = QWidget()
        v = QVBoxLayout(wrap)
        v.setContentsMargins(22, 20, 22, 12)
        v.setSpacing(16)

        head = QHBoxLayout()
        head.setSpacing(16)
        col = QVBoxLayout()
        col.setSpacing(2)
        self.fan_title = QLabel("CPU Fan 1")
        self.fan_title.setObjectName("H1")
        self.fan_sub = QLabel("")
        self.fan_sub.setObjectName("Muted")
        col.addWidget(self.fan_title)
        col.addWidget(self.fan_sub)
        head.addLayout(col)
        self.mode_seg = Seg(MODES, min_w=210)
        self.mode_seg.changed.connect(self._set_mode)
        head.addWidget(self.mode_seg)
        head.addStretch()
        rc = QVBoxLayout()
        rc.setSpacing(0)
        r1 = QHBoxLayout()
        r1.setSpacing(5)
        self.rpm_big = QLabel("----")
        self.rpm_big.setObjectName("RpmBig")
        ru = QLabel("RPM")
        ru.setObjectName("Unit")
        r1.addWidget(self.rpm_big)
        r1.addWidget(ru)
        r1.addStretch()
        rc.addLayout(r1)
        self.rpm_st = QLabel("")
        self.rpm_st.setObjectName("Faint")
        self.rpm_st.setAlignment(Qt.AlignRight)
        rc.addWidget(self.rpm_st)
        head.addLayout(rc)
        v.addLayout(head)

        self.stack = QStackedWidget()
        # order must match MODES indices: auto=0, fixed=1, curve=2
        self.stack.addWidget(self._build_auto_view())
        self.stack.addWidget(self._build_fixed_view())
        self.stack.addWidget(self._build_curve_view())
        v.addWidget(self.stack, 1)
        return _hbox_with(wrap)

    def _build_curve_view(self) -> QWidget:
        card, lay = _card()
        hd = QHBoxLayout()
        t = QLabel("Fan curve")
        t.setObjectName("Title")
        t.setStyleSheet("font-size:13px;")
        hd.addWidget(t)
        hd.addStretch()
        for txt, dash in (("Ramp up", False), ("Ramp down", True)):
            s = QLabel("— " if not dash else "┄ ")
            s.setObjectName("Muted")
            s2 = QLabel(txt)
            s2.setObjectName("Muted")
            hd.addWidget(s)
            hd.addWidget(s2)
            hd.addSpacing(10)
        lay.addLayout(hd)
        self.curve = CurveWidget(1)
        self.curve.curveChanged.connect(self._on_curve_drag)
        self.curve.editingChanged.connect(self._on_curve_edit)
        lay.addWidget(self.curve, 1)
        self.steps = QHBoxLayout()
        lay.addLayout(self.steps)
        hint = QLabel("Drag a point to change the temperature at which the fan steps "
                      "to that level. Changes are written to the EC after a short pause.")
        hint.setObjectName("Faint")
        hint.setWordWrap(True)
        lay.addWidget(hint)
        return card

    def _build_fixed_view(self) -> QWidget:
        card, lay = _card()
        row = QHBoxLayout()
        self.fixed_big = QLabel("0%")
        self.fixed_big.setObjectName("Big")
        duty = QLabel("duty")
        duty.setObjectName("Muted")
        row.addWidget(self.fixed_big)
        row.addWidget(duty)
        row.addStretch()
        self.fixed_lvl = QLabel("")
        self.fixed_lvl.setObjectName("Pill")
        row.addWidget(self.fixed_lvl)
        lay.addLayout(row)
        self.slider = QSlider(Qt.Horizontal)
        self.slider.setObjectName("FixedSlider")
        self.slider.setRange(0, 5)
        self.slider.setPageStep(1)
        self.slider.valueChanged.connect(self._set_level)
        lay.addWidget(self.slider)
        ticks = QHBoxLayout()
        self.tick_labels = []
        for pct in LEVEL_PCT:
            tl = QLabel(f"{pct}%")
            tl.setObjectName("Faint")
            tl.setAlignment(Qt.AlignCenter)
            ticks.addWidget(tl, 1)
            self.tick_labels.append(tl)
        lay.addLayout(ticks)
        hint = QLabel("In fixed mode the EC holds the fan at the selected level "
                      "regardless of temperature.")
        hint.setObjectName("Faint")
        lay.addWidget(hint)
        lay.addStretch()
        return card

    def _build_auto_view(self) -> QWidget:
        card, lay = _card()
        lay.addStretch()
        t = QLabel("Automatic control")
        t.setObjectName("H1")
        t.setAlignment(Qt.AlignCenter)
        lay.addWidget(t)
        p = QLabel("The embedded controller adjusts this fan on its own using the last curve "
                   "that was stored on the board. Strix Fans shows live data but does not "
                   "write anything while Auto is active.")
        p.setObjectName("Muted")
        p.setWordWrap(True)
        p.setAlignment(Qt.AlignCenter)
        lay.addWidget(p)
        now = QHBoxLayout()
        now.setSpacing(28)
        self.auto_vals = []
        for _ in range(3):
            cell = QVBoxLayout()
            cell.setSpacing(2)
            val = QLabel("--")
            val.setObjectName("Title")
            val.setStyleSheet("font-size:18px;")
            val.setAlignment(Qt.AlignCenter)
            cap = QLabel("")
            cap.setObjectName("Faint")
            cap.setAlignment(Qt.AlignCenter)
            cell.addWidget(val)
            cell.addWidget(cap)
            now.addLayout(cell)
            self.auto_vals.append((val, cap))
        now_wrap = QWidget()
        now_wrap.setLayout(now)
        lay.addWidget(now_wrap, 0, Qt.AlignCenter)
        lay.addStretch()
        return card

    # ---------------- footer ----------------
    def _build_footer(self) -> QFrame:
        f = QFrame()
        f.setObjectName("Footer")
        lay = QHBoxLayout(f)
        lay.setContentsMargins(20, 10, 20, 10)
        lay.setSpacing(10)
        lbl = QLabel("Update every")
        lbl.setObjectName("Muted")
        lay.addWidget(lbl)
        self.interval = QComboBox()
        for ms, txt in ((500, "0.5 s"), (1000, "1 s"), (2000, "2 s"), (5000, "5 s")):
            self.interval.addItem(txt, ms)
        self.interval.setCurrentIndex(1)
        self.interval.currentIndexChanged.connect(
            lambda i: self._set_interval(self.interval.itemData(i)))
        lay.addWidget(self.interval)
        lay.addStretch()
        reset = QPushButton("Reset to defaults")
        reset.setObjectName("Ghost")
        reset.setCursor(Qt.PointingHandCursor)
        reset.clicked.connect(self._reset_defaults)
        lay.addWidget(reset)
        load = QPushButton("Load profile…")
        load.setObjectName("Ghost")
        load.setCursor(Qt.PointingHandCursor)
        load.clicked.connect(self._load_profile)
        lay.addWidget(load)
        save = QPushButton("Save profile")
        save.setObjectName("Primary")
        save.setCursor(Qt.PointingHandCursor)
        save.clicked.connect(self._save_profile)
        lay.addWidget(save)
        return f

    # ---------------- actions ----------------
    def _set_interval(self, ms: int):
        self.timer.start(ms)
        self.poll()

    def _toast(self, msg: str):
        self.statusBar().showMessage(msg, 3000)

    def _select_fan(self, fan: int):
        self.selected = fan
        for f, r in self.rows.items():
            r.set_selected(f == fan)
        self.curve.fan = fan
        self.fan_title.setText(FAN_NAMES[fan])
        if self._snap:
            st = self._snap.fans[fan]
            self.mode_seg.set_value_silent(st.mode)
            self._show_view(st.mode)
            if st.mode == "curve":
                self._reload_curves()

    def _show_view(self, mode: str):
        self.stack.setCurrentIndex(MODES.index(mode))
        self.fan_sub.setText({"auto": "Auto mode · EC-controlled",
                              "fixed": "Fixed mode · manual duty",
                              "curve": "Curve mode · EC-controlled"}[mode])

    def _set_mode(self, mode: str):
        fan = self.selected
        try:
            self.backend.set_mode(fan, mode)
        except SysfsError as e:
            QMessageBox.warning(self, "Strix Fans", str(e))
        self._show_view(mode)
        if mode == "curve":
            self._reload_curves()

    def _reload_curves(self):
        fan = self.selected
        try:
            up = self.backend.read_curve(fan, "rampup")
            down = self.backend.read_curve(fan, "rampdown")
        except SysfsError:
            return
        self.curve.set_curves(up, down, self._snap.temp if self._snap else None)
        self._rebuild_steps()  # noqa: F841 — chips reflect freshly read curves

    def _rebuild_steps(self):
        while self.steps.count():
            it = self.steps.takeAt(0)
            w = it.widget()
            if w:
                w.deleteLater()
        for i, t in enumerate(self.curve.up):
            chip = QLabel(f"L{i+1}  {t}°C → {LEVEL_PCT[i+1]}%")
            chip.setObjectName("Step")
            self.steps.addWidget(chip)
        self.steps.addStretch()

    def _on_curve_drag(self, _fan, _which, _vals):
        self.backend.schedule_curve(self.selected, _which, _vals)
        self._rebuild_steps()

    def _on_curve_edit(self, editing: bool):
        if not editing:
            try:
                self.backend.flush_curves()
            except SysfsError as e:
                QMessageBox.warning(self, "Strix Fans", str(e))

    def _apply_level(self, level: int, write: bool):
        self.fixed_big.setText(f"{LEVEL_PCT[level]}%")
        self.fixed_lvl.setText(f"Level {level} of 5")
        for i, tl in enumerate(self.tick_labels):
            tl.setProperty("on", i == level)
            tl.style().unpolish(tl)
            tl.style().polish(tl)
        if write:
            try:
                self.backend.set_level(self.selected, level)
            except SysfsError as e:
                QMessageBox.warning(self, "Strix Fans", str(e))

    def _set_level(self, level: int):
        self._apply_level(level, write=True)

    def _set_power_mode(self, mode: str):
        try:
            self.backend.set_power_mode(mode)
        except SysfsError as e:
            QMessageBox.warning(self, "Strix Fans", str(e))
        self.power_desc.setText(POWER_DESC.get(mode, ""))

    def _reset_defaults(self):
        if not self.backend.available:
            return
        for f in FANS:
            up, down = DEFAULT_CURVES[f]
            try:
                self.backend.set_curve(f, "rampup", up, lo=0)
                self.backend.set_curve(f, "rampdown", down, lo=0)
            except SysfsError as e:
                QMessageBox.warning(self, "Strix Fans", str(e))
        self._reload_curves()

    def _save_profile(self):
        path, _ = QFileDialog.getSaveFileName(
            self, "Save profile", str(default_profile_path()), "JSON (*.json)")
        if not path:
            return
        snap = self._snap
        data = {
            "version": 1,
            "power_mode": snap.power_mode if snap else None,
            "fans": {
                str(f): {
                    "mode": snap.fans[f].mode,
                    "level": snap.fans[f].level,
                    "rampup": self.backend.read_curve(f, "rampup"),
                    "rampdown": self.backend.read_curve(f, "rampdown"),
                } for f in FANS
            },
        }
        try:
            save_profile(path, data)
            self._toast(f"Profile saved to {path}")
        except OSError as e:
            QMessageBox.warning(self, "Strix Fans", str(e))

    def _load_profile(self):
        path, _ = QFileDialog.getOpenFileName(
            self, "Load profile", str(default_profile_path().parent), "JSON (*.json)")
        if not path:
            return
        try:
            data = load_profile(path)
        except (OSError, ValueError) as e:
            QMessageBox.warning(self, "Strix Fans", str(e))
            return
        try:
            if data.get("power_mode"):
                self.backend.set_power_mode(data["power_mode"])
            for f in FANS:
                fd = data.get("fans", {}).get(str(f))
                if not fd:
                    continue
                self.backend.set_curve(f, "rampup", fd.get("rampup", [60, 70, 83, 95, 97]), lo=0)
                self.backend.set_curve(f, "rampdown", fd.get("rampdown", [40, 50, 80, 94, 96]), lo=0)
                if fd.get("mode") in MODES:
                    self.backend.set_mode(f, fd["mode"])
                if fd.get("level") is not None:
                    self.backend.set_level(f, fd["level"])
        except SysfsError as e:
            QMessageBox.warning(self, "Strix Fans", str(e))
            return
        self.poll()
        self._reload_curves()
        self._toast(f"Profile loaded from {path}")

    # ---------------- theme ----------------
    def apply_theme(self, dark: bool):
        self.dark = dark
        from PySide6.QtWidgets import QApplication
        QApplication.instance().setStyleSheet(qss(dark))
        self.theme_btn.setText("☀" if dark else "☾")
        for w in (self.curve, self.spark):
            w.set_dark(dark)

    def toggle_theme(self):
        from PySide6.QtCore import QSettings
        apply_theme(not self.dark)
        QSettings("StrixFans", "StrixFans").setValue("dark", not self.dark)

    # ---------------- polling ----------------
    def poll(self):
        try:
            snap = self.backend.snapshot()
        except SysfsError:
            self.pill.setText("● Driver not loaded")
            return
        self._snap = snap
        self.pill.setText("● Driver active")
        self.history.append(snap.temp)
        self.spark.set_data(self.history)
        self.temp_big.setText(str(snap.temp))
        self.temp_mm.setText(f"min {snap.temp_min}° · max {snap.temp_max}°")
        self.power_seg.set_value_silent(snap.power_mode)
        self.power_desc.setText(POWER_DESC.get(snap.power_mode, ""))
        st = snap.fans[self.selected]
        self.mode_seg.set_value_silent(st.mode)
        if self.stack.currentIndex() != MODES.index(st.mode):
            self._show_view(st.mode)
        self.rows[self.selected].set_rpm(st.rpm)
        for f in FANS:
            r = self.rows[f]
            r.set_rpm(snap.fans[f].rpm)
            r.set_mode(snap.fans[f].mode)
        self.rpm_big.setText(f"{st.rpm:,}")
        self.rpm_st.setText(f"level {st.level} · {LEVEL_PCT[st.level]}% duty")
        if self.stack.currentIndex() == 2:
            self.curve.set_curves(self.curve.up, self.curve.down, snap.temp)
            if not self.steps.count():
                self._rebuild_steps()
        elif self.stack.currentIndex() == 1:
            self.slider.blockSignals(True)
            self.slider.setValue(st.level)
            self.slider.blockSignals(False)
            self._apply_level(st.level, write=False)
        elif self.stack.currentIndex() == 2:
            self.auto_vals[0][0].setText(f"{snap.temp}°C")
            self.auto_vals[0][1].setText("CPU temp")
            self.auto_vals[1][0].setText(f"{st.rpm:,}")
            self.auto_vals[1][1].setText("RPM")
            self.auto_vals[2][0].setText(f"Level {st.level}")
            self.auto_vals[2][1].setText("Effective")


DEFAULT_CURVES = {
    1: ([60, 70, 83, 95, 97], [40, 50, 80, 94, 96]),
    2: ([60, 70, 83, 95, 97], [40, 50, 80, 94, 96]),
    3: ([20, 60, 83, 95, 97], [0, 50, 80, 94, 96]),
}


def default_profile_path() -> Path:
    home = Path.home()
    return home / ".config" / "strix-fans" / "profile.json"


def _hbox_with(w: QWidget) -> QHBoxLayout:
    lay = QHBoxLayout()
    lay.addWidget(w)
    return lay