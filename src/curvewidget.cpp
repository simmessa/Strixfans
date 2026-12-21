#include "curvewidget.h"

#include <QMouseEvent>
#include <QPainter>
#include <QPainterPath>
#include <cmath>

#include "backend.h"
#include "theme.h"

namespace strixfans {

namespace {
constexpr double kX0 = 30, kX1 = 100;
constexpr double kPadL = 46, kPadR = 16, kPadT = 18, kPadB = 30;
}

CurveWidget::CurveWidget(int fan, QWidget *parent)
    : QWidget(parent), m_fan(fan) {
    setMinimumSize(560, 260);
    setMouseTracking(true);
    setCursor(Qt::PointingHandCursor);
}

void CurveWidget::setCurves(const QVector<int> &up, const QVector<int> &down, int temp) {
    m_up = Backend::constrainCurve(up);
    m_down = Backend::constrainCurve(down);
    m_temp = temp;
    update();
}

void CurveWidget::setDark(bool dark) {
    m_dark = dark;
    update();
}

double CurveWidget::px(double t) const {
    const double w = width() - kPadL - kPadR;
    return kPadL + (t - kX0) / (kX1 - kX0) * w;
}

double CurveWidget::py(double p) const {
    const double h = height() - kPadT - kPadB;
    return kPadT + (1 - p / 100.0) * h;
}

double CurveWidget::unpx(double x) const {
    const double w = width() - kPadL - kPadR;
    return kX0 + (x - kPadL) / w * (kX1 - kX0);
}

double CurveWidget::interp(int temp) const {
    double duty = 0;
    double prevT = kX0;
    double prevD = 0;
    for (int i = 0; i < 5; ++i) {
        const double t = m_up[i];
        const double d = (i + 1) * 20.0;
        if (temp >= t) {
            duty = d;
            prevT = t;
            prevD = d;
        } else {
            duty = prevD + (d - prevD) * (temp - prevT) / (t - prevT);
            break;
        }
    }
    return duty;
}

void CurveWidget::drawPoint(QPainter &p, double t, double v, const QString &color,
                            double r, double w) {
    const auto &c = theme::palette(m_dark);
    p.setBrush(QColor(c.panel));
    p.setPen(QPen(QColor(color), w));
    p.drawEllipse(QPointF(px(t), py(v)), r, r);
}

bool CurveWidget::hit(const QPointF &pos, QString *which, int *index) const {
    double best = 12.0;
    bool found = false;
    const QVector<int> *series[2] = {&m_up, &m_down};
    const char *names[2] = {"up", "down"};
    for (int s = 0; s < 2; ++s) {
        for (int i = 0; i < 5; ++i) {
            const double dx = px((*series[s])[i]) - pos.x();
            const double dy = py((i + 1) * 20.0) - pos.y();
            const double d = std::sqrt(dx * dx + dy * dy);
            if (d < best) {
                best = d;
                found = true;
                *which = QLatin1String(names[s]);
                *index = i;
            }
        }
    }
    return found;
}

void CurveWidget::paintEvent(QPaintEvent *) {
    const auto &c = theme::palette(m_dark);
    QPainter p(this);
    p.setRenderHint(QPainter::Antialiasing);

    QPen grid(QColor(c.border), 1);
    QPen tick(QColor(c.faint));
    p.setFont(font());
    for (int t = 30; t <= 100; t += 10) {
        const double x = px(t);
        p.setPen(grid);
        p.drawLine(QPointF(x, kPadT), QPointF(x, height() - kPadB));
        p.setPen(tick);
        p.drawText(QRectF(x - 20, height() - kPadB + 6, 40, 16), Qt::AlignCenter,
                   QString("%1°").arg(t));
    }
    for (int pr = 0; pr <= 100; pr += 20) {
        const double y = py(pr);
        p.setPen(grid);
        p.drawLine(QPointF(kPadL, y), QPointF(width() - kPadR, y));
        p.setPen(tick);
        p.drawText(QRectF(0, y - 8, kPadL - 10, 16), Qt::AlignRight | Qt::AlignVCenter,
                   QString("%1%").arg(pr));
    }

    QVector<QPointF> upPts{QPointF(kX0, 0)}, downPts{QPointF(kX0, 0)};
    for (int i = 0; i < 5; ++i) {
        upPts.append(QPointF(m_up[i], (i + 1) * 20.0));
        downPts.append(QPointF(m_down[i], (i + 1) * 20.0));
    }
    upPts.append(QPointF(kX1, 100));
    downPts.append(QPointF(kX1, 100));

    auto toScene = [this](const QVector<QPointF> &pts) {
        QVector<QPointF> out;
        out.reserve(pts.size());
        for (const auto &pt : pts) out.append(QPointF(px(pt.x()), py(pt.y())));
        return out;
    };
    const auto upScene = toScene(upPts);
    const auto downScene = toScene(downPts);

    // hysteresis fill between the two curves
    QPainterPath path;
    path.moveTo(upScene.first());
    for (const auto &pt : upScene.mid(1)) path.lineTo(pt);
    for (int i = downScene.size() - 2; i >= 1; --i) path.lineTo(downScene[i]);
    path.closeSubpath();
    QColor fill(c.accent);
    fill.setAlpha(26);
    p.fillPath(path, QBrush(fill));

    QPen downPen(QColor(c.faint), 2, Qt::DashLine);
    p.setPen(downPen);
    p.drawPolyline(downScene);
    QPen upPen(QColor(c.accent), 2.5);
    upPen.setCapStyle(Qt::RoundCap);
    upPen.setJoinStyle(Qt::RoundJoin);
    p.setPen(upPen);
    p.drawPolyline(upScene);

    for (int i = 0; i < 5; ++i) {
        drawPoint(p, m_down[i], (i + 1) * 20.0, c.faint, 4.5, 2);
        drawPoint(p, m_up[i], (i + 1) * 20.0, c.accent, 5, 2.5);
    }

    if (m_temp >= 0) {
        const double x = px(m_temp);
        p.setPen(QPen(QColor(c.muted), 1, Qt::DashLine));
        p.drawLine(QPointF(x, kPadT), QPointF(x, height() - kPadB));
        const double y = py(interp(m_temp));
        QColor glow(c.accent);
        glow.setAlpha(64);
        p.setBrush(glow);
        p.setPen(Qt::NoPen);
        p.drawEllipse(QPointF(x, y), 7, 7);
        p.setBrush(QColor(c.accent));
        p.drawEllipse(QPointF(x, y), 3.5, 3.5);
    }
}

void CurveWidget::mousePressEvent(QMouseEvent *ev) {
    if (ev->button() == Qt::LeftButton) {
        QString which;
        int index;
        if (hit(ev->position(), &which, &index)) {
            m_dragging = true;
            m_dragWhich = which;
            m_dragIndex = index;
            emit editingChanged(true);
        }
    }
}

void CurveWidget::mouseMoveEvent(QMouseEvent *ev) {
    if (!m_dragging) return;
    QVector<int> vals = (m_dragWhich == QLatin1String("up")) ? m_up : m_down;
    int t = std::clamp(static_cast<int>(std::round(unpx(ev->position().x()))), 31, 100);
    vals[m_dragIndex] = t;
    vals = Backend::constrainCurve(vals);
    if (m_dragWhich == QLatin1String("up")) {
        m_up = vals;
        emit curveChanged(m_fan, QStringLiteral("rampup"), vals);
    } else {
        m_down = vals;
        emit curveChanged(m_fan, QStringLiteral("rampdown"), vals);
    }
    update();
}

void CurveWidget::mouseReleaseEvent(QMouseEvent *ev) {
    if (m_dragging && ev->button() == Qt::LeftButton) {
        m_dragging = false;
        emit editingChanged(false);
    }
}

}  // namespace strixfans