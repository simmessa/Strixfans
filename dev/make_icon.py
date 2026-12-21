"""Generate the app icon (assets/icon.png) offscreen."""
from __future__ import annotations

import os
import sys
from pathlib import Path

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import (
    QBrush, QColor, QPainter, QLinearGradient, QPainterPath, QPen,
)
from PySide6.QtWidgets import QApplication, QWidget


class Icon(QWidget):
    def paintEvent(self, _ev):
        p = QPainter(self)
        p.setRenderHint(QPainter.Antialiasing)
        n = self.width()
        path = QPainterPath()
        path.addRoundedRect(QRectF(0, 0, n, n), n * 0.22, n * 0.22)
        grad = QLinearGradient(0, 0, n, n)
        grad.setColorAt(0, QColor("#5457d6"))
        grad.setColorAt(1, QColor("#7c7ff0"))
        p.fillPath(path, QBrush(grad))

        # fan glyph
        p.translate(n / 2, n / 2)
        p.scale(n / 24, n / 24)
        pen = QPen(QColor("#ffffff"), 1.9)
        pen.setCapStyle(Qt.RoundCap)
        p.setPen(pen)
        for i in range(3):
            p.save()
            p.rotate(i * 120)
            p.drawArc(-7, -7, 14, 14, 20 * 16, 100 * 16)
            p.restore()
        p.setBrush(QBrush(QColor("#ffffff")))
        p.setPen(Qt.NoPen)
        p.drawEllipse(QPointF(0, 0), 2.1, 2.1)


def main() -> None:
    app = QApplication([])
    w = Icon()
    w.setFixedSize(256, 256)
    w.grab().save(str(Path(__file__).resolve().parent.parent / "assets" / "icon.png"))
    print("assets/icon.png")


if __name__ == "__main__":
    main()