"""Draggable temperature→duty curve editor (ramp-up + ramp-down)."""
from __future__ import annotations

from PySide6.QtCore import QPointF, QRectF, Qt, Signal
from PySide6.QtGui import QBrush, QColor, QPainter, QPainterPath, QPen, QPolygonF
from PySide6.QtWidgets import QWidget

from .backend import CURVE_HI, CURVE_LO, constrain_curve
from .theme import palette

X0, X1 = 30, 100          # temperature axis
P0, P1 = 0, 100           # duty axis
PAD_L, PAD_R, PAD_T, PAD_B = 46, 16, 18, 30


class CurveWidget(QWidget):
    curveChanged = Signal(int, str, list)   # fan, "rampup"|"rampdown", values
    editingChanged = Signal(bool)

    def __init__(self, fan: int, parent=None):
        super().__init__(parent)
        self.fan = fan
        self.up = [60, 70, 83, 95, 97]
        self.down = [40, 50, 80, 94, 96]
        self.temp = None            # live CPU temp for the marker
        self._drag: tuple | None = None   # ("up"|"down", index)
        self.setMinimumSize(560, 260)
        self.setMouseTracking(True)
        self.setCursor(Qt.PointingHandCursor)

    # ---- data ----
    def set_curves(self, up, down, temp=None):
        self.up = constrain_curve(up)
        self.down = constrain_curve(down)
        self.temp = temp
        self.update()

    def _px(self, t: float) -> float:
        w = self.width() - PAD_L - PAD_R
        return PAD_L + (t - X0) / (X1 - X0) * w

    def _py(self, p: float) -> float:
        h = self.height() - PAD_T - PAD_B
        return PAD_T + (1 - p / P1) * h

    def _unpx(self, x: float) -> float:
        w = self.width() - PAD_L - PAD_R
        return X0 + (x - PAD_L) / w * (X1 - X0)

    def _uny(self, y: float) -> float:
        h = self.height() - PAD_T - PAD_B
        return (1 - (y - PAD_T) / h) * P1

    # ---- painting ----
    def paintEvent(self, _ev):
        c = palette(self._dark)
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)

        # grid + axis labels
        pen_grid = QPen(QColor(c["border"]), 1)
        pen_tick = QPen(QColor(c["faint"]))
        p.setFont(self.font())
        t = X0
        while t <= X1:
            x = self._px(t)
            p.setPen(pen_grid)
            p.drawLine(int(x), PAD_T, int(x), self.height() - PAD_B)
            p.setPen(pen_tick)
            p.drawText(QRectF(x - 20, self.height() - PAD_B + 6, 40, 16),
                       Qt.AlignCenter, f"{t}°")
            t += 10
        pr = P0
        while pr <= P1:
            y = self._py(pr)
            p.setPen(pen_grid)
            p.drawLine(PAD_L, int(y), self.width() - PAD_R, int(y))
            p.setPen(pen_tick)
            p.drawText(QRectF(0, y - 8, PAD_L - 10, 16),
                       Qt.AlignRight | Qt.AlignVCenter, f"{pr}%")
            pr += 20

        up_pts = [(X0, 0)] + [(t, lv * 20) for t, lv in zip(self.up, range(1, 6))] + [(X1, 100)]
        dn_pts = [(X0, 0)] + [(t, lv * 20) for t, lv in zip(self.down, range(1, 6))] + [(X1, 100)]

        # hysteresis fill
        path = QPainterPath()
        path.moveTo(self._px(up_pts[0][0]), self._py(up_pts[0][1]))
        for t, v in up_pts[1:]:
            path.lineTo(self._px(t), self._py(v))
        for t, v in reversed(dn_pts[1:-1]):
            path.lineTo(self._px(t), self._py(v))
        path.closeSubpath()
        fill = QColor(c["accent"])
        fill.setAlpha(26)
        p.fillPath(path, QBrush(fill))

        # ramp-down dashed, ramp-up solid
        p.setPen(QPen(QColor(c["faint"]), 2, Qt.DashLine))
        p.drawPolyline(QPolygonF([QPointF(self._px(t), self._py(v)) for t, v in dn_pts]))
        pen_up = QPen(QColor(c["accent"]), 2.5)
        pen_up.setCapStyle(Qt.RoundCap)
        pen_up.setJoinStyle(Qt.RoundJoin)
        p.setPen(pen_up)
        p.drawPolyline(QPolygonF([QPointF(self._px(t), self._py(v)) for t, v in up_pts]))

        # points
        for t, lv in zip(self.down, range(1, 6)):
            self._draw_point(p, t, lv * 20, c["faint"], 4.5, 2)
        for t, lv in zip(self.up, range(1, 6)):
            self._draw_point(p, t, lv * 20, c["accent"], 5, 2.5)

        # live operating point + "now" marker
        if self.temp is not None:
            x = self._px(self.temp)
            p.setPen(QPen(QColor(c["muted"]), 1, Qt.DashLine))
            p.drawLine(int(x), PAD_T, int(x), self.height() - PAD_B)
            op = self._interp(self.temp)
            glow = QColor(c["accent"])
            glow.setAlpha(64)
            p.setBrush(QBrush(glow))
            p.setPen(Qt.NoPen)
            p.drawEllipse(QPointF(x, self._py(op)), 7, 7)
            p.setBrush(QBrush(QColor(c["accent"])))
            p.drawEllipse(QPointF(x, self._py(op)), 3.5, 3.5)

    def _draw_point(self, p: QPainter, t, v, color, r, wdt):
        c = palette(self._dark)
        p.setBrush(QBrush(QColor(c["panel"])))
        p.setPen(QPen(QColor(color), wdt))
        p.drawEllipse(QPointF(self._px(t), self._py(v)), r, r)

    def _interp(self, temp: float) -> float:
        pts = list(zip(self.up, range(1, 6)))
        duty = 0
        for i, (t, lv) in enumerate(pts):
            if temp >= t:
                duty = lv * 20
            else:
                t0, lv0 = pts[i - 1] if i else (X0, 0)
                duty = lv0 * 20 + (lv * 20 - lv0 * 20) * (temp - t0) / (t - t0)
                break
        return duty

    # ---- interaction ----
    def _hit(self, pos: QPointF):
        best, bd = None, 12.0
        for which, vals in (("up", self.up), ("down", self.down)):
            for i, t in enumerate(vals):
                d = ((self._px(t) - pos.x()) ** 2 + (self._py((i + 1) * 20) - pos.y()) ** 2) ** 0.5
                if d < bd:
                    best, bd = (which, i), d
        return best

    def mousePressEvent(self, ev):
        if ev.button() == Qt.LeftButton:
            hit = self._hit(ev.position())
            if hit:
                self._drag = hit
                self.editingChanged.emit(True)

    def mouseMoveEvent(self, ev):
        if not self._drag:
            return
        which, i = self._drag
        vals = list(self.up if which == "up" else self.down)
        t = round(self._unpx(ev.position().x()))
        t = min(max(t, X0 + 1), X1)
        vals[i] = t
        if which == "up":
            self.up = constrain_curve(vals)
        else:
            self.down = constrain_curve(vals)
        self.curveChanged.emit(self.fan, which, self.up if which == "up" else self.down)
        self.update()

    def mouseReleaseEvent(self, ev):
        if self._drag:
            self._drag = None
            self.editingChanged.emit(False)

    _dark = False

    def set_dark(self, dark: bool):
        self._dark = dark
        self.update()