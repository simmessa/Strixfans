#pragma once
#include <QVector>
#include <QWidget>

class QPainter;
class QMouseEvent;
class QPaintEvent;

namespace strixfans {

class CurveWidget : public QWidget {
    Q_OBJECT
public:
    explicit CurveWidget(int fan, QWidget *parent = nullptr);

    void setCurves(const QVector<int> &up, const QVector<int> &down, int temp);
    void setDark(bool dark);
    const QVector<int> &up() const { return m_up; }
    const QVector<int> &down() const { return m_down; }
    int fan() const { return m_fan; }
    void setFan(int fan) { m_fan = fan; }

signals:
    void curveChanged(int fan, const QString &which, const QVector<int> &vals);
    void editingChanged(bool editing);

protected:
    void paintEvent(QPaintEvent *) override;
    void mousePressEvent(QMouseEvent *) override;
    void mouseMoveEvent(QMouseEvent *) override;
    void mouseReleaseEvent(QMouseEvent *) override;

private:
    double px(double t) const;
    double py(double p) const;
    double unpx(double x) const;
    double interp(int temp) const;
    void drawPoint(QPainter &p, double t, double v, const QString &color, double r, double w);
    bool hit(const QPointF &pos, QString *which, int *index) const;

    int m_fan;
    QVector<int> m_up{60, 70, 83, 95, 97};
    QVector<int> m_down{40, 50, 80, 94, 96};
    int m_temp = -1;
    bool m_dark = false;
    bool m_dragging = false;
    QString m_dragWhich;
    int m_dragIndex = -1;
};

}  // namespace strixfans