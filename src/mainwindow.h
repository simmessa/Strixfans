#pragma once
#include <QFrame>
#include <QMainWindow>
#include <QVector>
#include <QWidget>

#include "autostart.h"
#include "backend.h"
#include "curvewidget.h"

class QComboBox;
class QHBoxLayout;
class QLabel;
class QMenu;
class QMouseEvent;
class QPushButton;
class QSlider;
class QStackedWidget;
class QTimer;

namespace strixfans {

class Seg : public QFrame {
    Q_OBJECT
public:
    explicit Seg(const QStringList &options, QWidget *parent = nullptr);
    void setValueSilent(const QString &value);
    QString value() const { return m_value; }

signals:
    void changed(const QString &value);

private:
    void pick(const QString &value);
    QString m_value;
    bool m_block = false;
    QMap<QString, QPushButton *> m_buttons;
};

class FanRow : public QFrame {
    Q_OBJECT
public:
    explicit FanRow(int fan, QWidget *parent = nullptr);
    void mousePressEvent(QMouseEvent *ev) override;
    void setSelected(bool sel);
    void setRpm(int rpm);
    void setMode(const QString &mode);

signals:
    void clicked(int fan);

private:
    int m_fan;
    QLabel *m_rpm;
    QLabel *m_badge;
    QWidget *m_icon;
};

class Sparkline : public QWidget {
    Q_OBJECT
public:
    explicit Sparkline(QWidget *parent = nullptr);
    void setDark(bool dark);
    void setData(const QVector<int> &data);

protected:
    void paintEvent(QPaintEvent *) override;

private:
    QVector<int> m_data;
    bool m_dark = false;
};

class MainWindow : public QMainWindow {
    Q_OBJECT
public:
    explicit MainWindow(Backend *backend, QWidget *parent = nullptr);

    void applyTheme(bool dark);
    void poll();

private slots:
    void onThemeToggle();
    void onModeChanged(const QString &mode);
    void onPowerChanged(const QString &mode);
    void onFanSelected(int fan);
    void onSliderChanged(int level);
    void onCurveDrag(int fan, const QString &which, const QVector<int> &vals);
    void onCurveEditEnd(bool editing);
    void onIntervalChanged(int index);
    void onSaveProfile();
    void onLoadProfile();
    void onResetDefaults();
    void onAutostartToggled(bool on);
    void showMenu();

private:
    QWidget *buildHeader();
    QWidget *buildSidebar();
    QWidget *buildMain();
    QWidget *buildFooter();
    QWidget *buildCurveView();
    QWidget *buildFixedView();
    QWidget *buildAutoView();
    void showView(const QString &mode);
    void reloadCurves();
    void rebuildSteps();
    void applyLevel(int level, bool write);
    void warn(const QString &message);

    Backend *m_backend;
    Autostart m_autostart;
    bool m_dark = false;
    int m_selected = 1;
    bool m_hasSnap = false;
    Snapshot m_snap;
    QVector<int> m_history;

    QLabel *m_pill = nullptr;
    QPushButton *m_themeBtn = nullptr;
    QLabel *m_tempBig = nullptr;
    QLabel *m_tempMm = nullptr;
    Sparkline *m_spark = nullptr;
    Seg *m_powerSeg = nullptr;
    QLabel *m_powerDesc = nullptr;
    FanRow *m_rows[4] = {};
    Seg *m_modeSeg = nullptr;
    QLabel *m_fanTitle = nullptr;
    QLabel *m_fanSub = nullptr;
    QLabel *m_rpmBig = nullptr;
    QLabel *m_rpmSt = nullptr;
    QStackedWidget *m_stack = nullptr;
    CurveWidget *m_curve = nullptr;
    QHBoxLayout *m_steps = nullptr;
    QLabel *m_fixedBig = nullptr;
    QLabel *m_fixedLvl = nullptr;
    QSlider *m_slider = nullptr;
    QVector<QLabel *> m_ticks;
    QLabel *m_autoVal[3] = {};
    QLabel *m_autoCap[3] = {};
    QComboBox *m_interval = nullptr;
    QTimer *m_timer = nullptr;
};

}  // namespace strixfans