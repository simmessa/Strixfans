#include "mainwindow.h"

#include <QApplication>
#include <QComboBox>
#include <QFileDialog>
#include <QFileInfo>
#include <QJsonArray>
#include <QFrame>
#include <QHBoxLayout>
#include <QLabel>
#include <QLocale>
#include <QMenu>
#include <QMouseEvent>
#include <QMessageBox>
#include <QPainter>
#include <QPushButton>
#include <QSettings>
#include <QSlider>
#include <QStackedWidget>
#include <QStatusBar>
#include <QTimer>
#include <QVBoxLayout>
#include <algorithm>

#include "profile.h"
#include "theme.h"

namespace strixfans {

namespace {

const char *kPowerDesc[] = {"",
                            "Quiet — reduced TDP for the lowest noise floor.",
                            "Balanced — full 55 W sustained TDP with a moderate acoustic target.",
                            "Performance — highest sustained power, fans favour cooling over noise."};

const std::array<QVector<int>, 4> kDefaultCurves = {{
    {},
    {60, 70, 83, 95, 97},
    {60, 70, 83, 95, 97},
    {20, 60, 83, 95, 97},
}};
const std::array<QVector<int>, 4> kDefaultDown = {{
    {},
    {40, 50, 80, 94, 96},
    {40, 50, 80, 94, 96},
    {0, 50, 80, 94, 96},
}};

QVector<int> toIntVector(const QJsonArray &arr) {
    QVector<int> out;
    for (const QJsonValue &v : arr) out.append(v.toInt());
    return out;
}

QString cap(const QString &s) {
    return s.left(1).toUpper() + s.mid(1);
}

QLabel *label(const QString &objectName) {
    auto *l = new QLabel;
    l->setObjectName(objectName);
    return l;
}

class FanIcon : public QWidget {
public:
    explicit FanIcon(QWidget *parent = nullptr) : QWidget(parent) {
        setFixedSize(30, 30);
    }
    void setColor(const QString &c) {
        m_color = c;
        update();
    }

protected:
    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(QColor(m_color), 1.8));
        p.translate(15, 15);
        for (int i = 0; i < 3; ++i) {
            p.save();
            p.rotate(i * 120);
            p.drawArc(QRectF(-7, -7, 14, 14), 20 * 16, 100 * 16);
            p.restore();
        }
        p.setBrush(QColor(m_color));
        p.setPen(Qt::NoPen);
        p.drawEllipse(QPointF(0, 0), 2, 2);
    }

private:
    QString m_color{QLatin1String("#6b7280")};
};

}  // namespace

// ---------------------------------------------------------------- Sparkline
Sparkline::Sparkline(QWidget *parent) : QWidget(parent) { setFixedHeight(44); }

void Sparkline::setDark(bool dark) {
    m_dark = dark;
    update();
}

void Sparkline::setData(const QVector<int> &data) {
    m_data = data;
    if (m_data.size() > 64) m_data = m_data.mid(m_data.size() - 64);
    update();
}

void Sparkline::paintEvent(QPaintEvent *) {
    if (m_data.size() < 2) return;
    const auto &c = theme::palette(m_dark);
    QPainter p(this);
    p.setRenderHint(QPainter::Antialiasing);
    const int w = width(), h = height();
    const int lo = *std::min_element(m_data.cbegin(), m_data.cend());
    const int hi = *std::max_element(m_data.cbegin(), m_data.cend());
    const double span = std::max(hi - lo, 1);
    QVector<QPointF> pts;
    for (int i = 0; i < m_data.size(); ++i) {
        const double x = 3 + i * (w - 6.0) / (m_data.size() - 1);
        const double y = h - 5 - (m_data[i] - lo) / span * (h - 10);
        pts.append({x, y});
    }
    p.setPen(QPen(QColor(c.accent), 2));
    p.drawPolyline(pts);
    p.setBrush(QColor(c.accent));
    p.setPen(Qt::NoPen);
    p.drawEllipse(QPointF(pts.last().x(), pts.last().y()), 2.5, 2.5);
}

// ---------------------------------------------------------------- Seg
Seg::Seg(const QStringList &options, QWidget *parent) : QFrame(parent) {
    setObjectName(QStringLiteral("SegWrap"));
    auto *lay = new QHBoxLayout(this);
    lay->setContentsMargins(3, 3, 3, 3);
    lay->setSpacing(3);
    for (const QString &opt : options) {
        auto *b = new QPushButton(opt);
        b->setObjectName(QStringLiteral("Seg"));
        b->setCheckable(true);
        b->setCursor(Qt::PointingHandCursor);
        connect(b, &QPushButton::clicked, this, [this, opt]() { pick(opt); });
        lay->addWidget(b);
        m_buttons.insert(opt, b);
    }
}

void Seg::pick(const QString &value) {
    if (m_block || value == m_value) return;
    m_value = value;
    m_block = true;
    for (auto it = m_buttons.cbegin(); it != m_buttons.cend(); ++it)
        it.value()->setChecked(it.key() == value);
    m_block = false;
    emit changed(value);
}

void Seg::setValueSilent(const QString &value) {
    m_value = value;
    m_block = true;
    for (auto it = m_buttons.cbegin(); it != m_buttons.cend(); ++it)
        it.value()->setChecked(it.key() == value);
    m_block = false;
}

// ---------------------------------------------------------------- FanRow
FanRow::FanRow(int fan, QWidget *parent) : QFrame(parent), m_fan(fan) {
    setObjectName(QStringLiteral("Row"));
    setCursor(Qt::PointingHandCursor);
    auto *lay = new QHBoxLayout(this);
    lay->setContentsMargins(10, 8, 10, 8);
    lay->setSpacing(10);
    m_icon = new FanIcon;
    lay->addWidget(m_icon);
    auto *col = new QVBoxLayout;
    col->setSpacing(1);
    auto *nm = new QLabel(Backend::kFanNames[fan]);
    nm->setStyleSheet(QStringLiteral("font-size:13px; font-weight:600;"));
    auto *sub = label(QStringLiteral("Faint"));
    sub->setText(QStringLiteral("fan%1").arg(fan));
    col->addWidget(nm);
    col->addWidget(sub);
    lay->addLayout(col);
    lay->addStretch();
    m_rpm = label(QStringLiteral("RpmBig"));
    m_rpm->setText(QStringLiteral("----"));
    m_rpm->setStyleSheet(QStringLiteral("font-size:13px;"));
    m_rpm->setAlignment(Qt::AlignRight);
    auto *unit = label(QStringLiteral("Faint"));
    unit->setText(QStringLiteral("RPM"));
    unit->setAlignment(Qt::AlignRight);
    auto *rc = new QVBoxLayout;
    rc->setSpacing(0);
    rc->addWidget(m_rpm);
    rc->addWidget(unit);
    lay->addLayout(rc);
    m_badge = label(QStringLiteral("Badge"));
    lay->addWidget(m_badge);
}

void FanRow::mousePressEvent(QMouseEvent *ev) {
    if (ev->button() == Qt::LeftButton)
        emit clicked(m_fan);
    QFrame::mousePressEvent(ev);
}

void FanRow::setSelected(bool sel) {
    setProperty("selected", sel);
    style()->unpolish(this);
    style()->polish(this);
    static_cast<FanIcon *>(m_icon)->setColor(sel ? QStringLiteral("#5457d6")
                                                 : QStringLiteral("#6b7280"));
}

void FanRow::setRpm(int rpm) {
    m_rpm->setText(QLocale(QLocale::English).toString(rpm));
}

void FanRow::setMode(const QString &mode) {
    m_badge->setText(cap(mode));
    m_badge->setProperty("mode", mode);
    m_badge->style()->unpolish(m_badge);
    m_badge->style()->polish(m_badge);
}

// ---------------------------------------------------------------- MainWindow
MainWindow::MainWindow(Backend *backend, QWidget *parent)
    : QMainWindow(parent), m_backend(backend) {
    setWindowTitle(QStringLiteral("Strix Fans"));
    resize(1160, 740);

    auto *root = new QWidget;
    root->setObjectName(QStringLiteral("Root"));
    setCentralWidget(root);
    auto *v = new QVBoxLayout(root);
    v->setContentsMargins(0, 0, 0, 0);
    v->setSpacing(0);
    v->addWidget(buildHeader());
    auto *body = new QHBoxLayout;
    body->setSpacing(0);
    body->addWidget(buildSidebar());
    body->addWidget(buildMain(), 1);
    v->addLayout(body, 1);
    v->addWidget(buildFooter());

    m_timer = new QTimer(this);
    connect(m_timer, &QTimer::timeout, this, &MainWindow::poll);
    m_timer->start(1000);
    poll();
}

QWidget *MainWindow::buildHeader() {
    auto *h = new QFrame;
    h->setObjectName(QStringLiteral("Header"));
    auto *lay = new QHBoxLayout(h);
    lay->setContentsMargins(20, 12, 20, 12);
    lay->setSpacing(12);
    auto *logo = label(QStringLiteral("Logo"));
    logo->setText(QStringLiteral("S"));
    logo->setFixedSize(28, 28);
    logo->setAlignment(Qt::AlignCenter);
    lay->addWidget(logo);
    auto *t = new QVBoxLayout;
    t->setSpacing(0);
    auto *title = label(QStringLiteral("Title"));
    title->setText(QStringLiteral("Strix Fans"));
    auto *sub = label(QStringLiteral("Subtitle"));
    sub->setText(QStringLiteral("ec_su_axb35 · Sixunited AXB35-02"));
    t->addWidget(title);
    t->addWidget(sub);
    lay->addLayout(t);
    lay->addStretch();
    m_pill = label(QStringLiteral("Pill"));
    m_pill->setText(QStringLiteral("…"));
    lay->addWidget(m_pill);
    m_themeBtn = new QPushButton;
    m_themeBtn->setObjectName(QStringLiteral("Icon"));
    m_themeBtn->setFixedSize(32, 32);
    m_themeBtn->setCursor(Qt::PointingHandCursor);
    connect(m_themeBtn, &QPushButton::clicked, this, &MainWindow::onThemeToggle);
    lay->addWidget(m_themeBtn);
    auto *gear = new QPushButton;
    gear->setObjectName(QStringLiteral("Icon"));
    gear->setText(QStringLiteral("⚙"));
    gear->setFixedSize(32, 32);
    gear->setCursor(Qt::PointingHandCursor);
    connect(gear, &QPushButton::clicked, this, &MainWindow::showMenu);
    lay->addWidget(gear);
    return h;
}

void MainWindow::showMenu() {
    QMenu menu(this);
    QAction *act = menu.addAction(QStringLiteral("Launch at login"));
    act->setCheckable(true);
    act->setChecked(m_autostart.isInstalled());
    connect(act, &QAction::toggled, this, &MainWindow::onAutostartToggled);
    menu.exec(m_themeBtn->mapToGlobal(m_themeBtn->rect().bottomRight()));
}

void MainWindow::onAutostartToggled(bool on) {
    if (on) {
        const QString path = m_autostart.install();
        statusBar()->showMessage(path.isEmpty() ? QStringLiteral("Autostart failed")
                                                : QStringLiteral("Added to startup: ") + path,
                                 3000);
    } else {
        m_autostart.remove();
        statusBar()->showMessage(QStringLiteral("Removed from startup"), 3000);
    }
}

QWidget *MainWindow::buildSidebar() {
    auto *side = new QWidget;
    side->setFixedWidth(292);
    auto *v = new QVBoxLayout(side);
    v->setContentsMargins(16, 16, 12, 16);
    v->setSpacing(14);

    // temperature card
    auto *tempCard = new QFrame;
    tempCard->setObjectName(QStringLiteral("Card"));
    auto *tv = new QVBoxLayout(tempCard);
    tv->setContentsMargins(16, 12, 16, 14);
    tv->setSpacing(8);
    auto *row = new QHBoxLayout;
    m_tempBig = label(QStringLiteral("Big"));
    m_tempBig->setText(QStringLiteral("--"));
    auto *unit = label(QStringLiteral("Unit"));
    unit->setText(QStringLiteral("°C"));
    row->addWidget(m_tempBig);
    row->addWidget(unit);
    row->addStretch();
    m_tempMm = label(QStringLiteral("Muted"));
    row->addWidget(m_tempMm);
    tv->addLayout(row);
    auto *capLbl = label(QStringLiteral("Muted"));
    capLbl->setText(QStringLiteral("CPU temperature (temp1)"));
    tv->addWidget(capLbl);
    m_spark = new Sparkline;
    tv->addWidget(m_spark);
    v->addWidget(tempCard);

    // power mode card
    auto *powCard = new QFrame;
    powCard->setObjectName(QStringLiteral("Card"));
    auto *pv = new QVBoxLayout(powCard);
    pv->setContentsMargins(16, 12, 16, 14);
    pv->setSpacing(8);
    auto *head = label(QStringLiteral("CardHead"));
    head->setText(QStringLiteral("APU POWER MODE"));
    pv->addWidget(head);
    m_powerSeg = new Seg({cap(Backend::kPowerModes[1]), cap(Backend::kPowerModes[2]),
                          cap(Backend::kPowerModes[3])});
    m_powerSeg->setMinimumWidth(250);
    connect(m_powerSeg, &Seg::changed, this, &MainWindow::onPowerChanged);
    pv->addWidget(m_powerSeg);
    m_powerDesc = label(QStringLiteral("Muted"));
    m_powerDesc->setWordWrap(true);
    pv->addWidget(m_powerDesc);
    v->addWidget(powCard);

    // fan list card
    auto *fanCard = new QFrame;
    fanCard->setObjectName(QStringLiteral("Card"));
    auto *fv = new QVBoxLayout(fanCard);
    fv->setContentsMargins(10, 6, 10, 10);
    fv->setSpacing(6);
    auto *fh = label(QStringLiteral("CardHead"));
    fh->setText(QStringLiteral("FANS"));
    fv->addWidget(fh);
    for (int f = 1; f <= 3; ++f) {
        m_rows[f] = new FanRow(f);
        connect(m_rows[f], &FanRow::clicked, this, &MainWindow::onFanSelected);
        fv->addWidget(m_rows[f]);
    }
    m_rows[1]->setSelected(true);
    v->addWidget(fanCard, 1);
    return side;
}

QWidget *MainWindow::buildMain() {
    auto *wrap = new QWidget;
    auto *v = new QVBoxLayout(wrap);
    v->setContentsMargins(22, 20, 22, 12);
    v->setSpacing(16);

    auto *head = new QHBoxLayout;
    head->setSpacing(16);
    auto *col = new QVBoxLayout;
    col->setSpacing(2);
    m_fanTitle = label(QStringLiteral("H1"));
    m_fanTitle->setText(QStringLiteral("CPU Fan 1"));
    m_fanSub = label(QStringLiteral("Muted"));
    col->addWidget(m_fanTitle);
    col->addWidget(m_fanSub);
    head->addLayout(col);
    m_modeSeg = new Seg({cap(Backend::kModes[1]), cap(Backend::kModes[2]), cap(Backend::kModes[3])});
    m_modeSeg->setMinimumWidth(210);
    connect(m_modeSeg, &Seg::changed, this, &MainWindow::onModeChanged);
    head->addWidget(m_modeSeg);
    head->addStretch();
    auto *rc = new QVBoxLayout;
    rc->setSpacing(0);
    auto *r1 = new QHBoxLayout;
    r1->setSpacing(5);
    m_rpmBig = label(QStringLiteral("RpmBig"));
    m_rpmBig->setText(QStringLiteral("----"));
    auto *ru = label(QStringLiteral("Unit"));
    ru->setText(QStringLiteral("RPM"));
    r1->addWidget(m_rpmBig);
    r1->addWidget(ru);
    r1->addStretch();
    rc->addLayout(r1);
    m_rpmSt = label(QStringLiteral("Faint"));
    m_rpmSt->setAlignment(Qt::AlignRight);
    rc->addWidget(m_rpmSt);
    head->addLayout(rc);
    v->addLayout(head);

    m_stack = new QStackedWidget;
    // order matches Backend::kModes indices: auto=0, fixed=1, curve=2
    m_stack->addWidget(buildAutoView());
    m_stack->addWidget(buildFixedView());
    m_stack->addWidget(buildCurveView());
    v->addWidget(m_stack, 1);
    return wrap;
}

QWidget *MainWindow::buildCurveView() {
    auto *f = new QFrame;
    f->setObjectName(QStringLiteral("Card"));
    auto *lay = new QVBoxLayout(f);
    lay->setContentsMargins(16, 12, 16, 14);
    lay->setSpacing(8);
    auto *hd = new QHBoxLayout;
    auto *t = label(QStringLiteral("Title"));
    t->setText(QStringLiteral("Fan curve"));
    t->setStyleSheet(QStringLiteral("font-size:13px;"));
    hd->addWidget(t);
    hd->addStretch();
    for (const auto &entry : {QStringLiteral("— Ramp up"), QStringLiteral("┄ Ramp down")}) {
        auto *l = label(QStringLiteral("Muted"));
        l->setText(entry);
        hd->addWidget(l);
        hd->addSpacing(10);
    }
    lay->addLayout(hd);
    m_curve = new CurveWidget(m_selected);
    connect(m_curve, &CurveWidget::curveChanged, this, &MainWindow::onCurveDrag);
    connect(m_curve, &CurveWidget::editingChanged, this, &MainWindow::onCurveEditEnd);
    lay->addWidget(m_curve, 1);
    m_steps = new QHBoxLayout;
    lay->addLayout(m_steps);
    auto *hint = label(QStringLiteral("Faint"));
    hint->setText(QStringLiteral("Drag a point to change the temperature at which the fan "
                                 "steps to that level. Changes are written to the EC after "
                                 "a short pause."));
    hint->setWordWrap(true);
    lay->addWidget(hint);
    return f;
}

QWidget *MainWindow::buildFixedView() {
    auto *f = new QFrame;
    f->setObjectName(QStringLiteral("Card"));
    auto *lay = new QVBoxLayout(f);
    lay->setContentsMargins(16, 12, 16, 14);
    lay->setSpacing(10);
    auto *row = new QHBoxLayout;
    m_fixedBig = label(QStringLiteral("Big"));
    m_fixedBig->setText(QStringLiteral("0%"));
    auto *duty = label(QStringLiteral("Muted"));
    duty->setText(QStringLiteral("duty"));
    row->addWidget(m_fixedBig);
    row->addWidget(duty);
    row->addStretch();
    m_fixedLvl = label(QStringLiteral("Pill"));
    row->addWidget(m_fixedLvl);
    lay->addLayout(row);
    m_slider = new QSlider(Qt::Horizontal);
    m_slider->setObjectName(QStringLiteral("FixedSlider"));
    m_slider->setRange(0, 5);
    m_slider->setPageStep(1);
    connect(m_slider, &QSlider::valueChanged, this, &MainWindow::onSliderChanged);
    lay->addWidget(m_slider);
    auto *ticks = new QHBoxLayout;
    for (int pct : Backend::kLevelPct) {
        auto *tl = label(QStringLiteral("Faint"));
        tl->setText(QStringLiteral("%1%").arg(pct));
        tl->setAlignment(Qt::AlignCenter);
        ticks->addWidget(tl, 1);
        m_ticks.append(tl);
    }
    lay->addLayout(ticks);
    auto *hint = label(QStringLiteral("Faint"));
    hint->setText(QStringLiteral("In fixed mode the EC holds the fan at the selected level "
                                 "regardless of temperature."));
    lay->addWidget(hint);
    lay->addStretch();
    return f;
}

QWidget *MainWindow::buildAutoView() {
    auto *f = new QFrame;
    f->setObjectName(QStringLiteral("Card"));
    auto *lay = new QVBoxLayout(f);
    lay->setContentsMargins(16, 12, 16, 14);
    lay->setSpacing(10);
    lay->addStretch();
    auto *t = label(QStringLiteral("H1"));
    t->setText(QStringLiteral("Automatic control"));
    t->setAlignment(Qt::AlignCenter);
    lay->addWidget(t);
    auto *p = label(QStringLiteral("Muted"));
    p->setText(QStringLiteral("The embedded controller adjusts this fan on its own using the "
                              "last curve that was stored on the board. Strix Fans shows live "
                              "data but does not write anything while Auto is active."));
    p->setWordWrap(true);
    p->setAlignment(Qt::AlignCenter);
    lay->addWidget(p);
    auto *now = new QHBoxLayout;
    now->setSpacing(28);
    for (int i = 0; i < 3; ++i) {
        auto *cell = new QVBoxLayout;
        cell->setSpacing(2);
        m_autoVal[i] = label(QStringLiteral("Title"));
        m_autoVal[i]->setText(QStringLiteral("--"));
        m_autoVal[i]->setStyleSheet(QStringLiteral("font-size:18px;"));
        m_autoVal[i]->setAlignment(Qt::AlignCenter);
        m_autoCap[i] = label(QStringLiteral("Faint"));
        m_autoCap[i]->setAlignment(Qt::AlignCenter);
        cell->addWidget(m_autoVal[i]);
        cell->addWidget(m_autoCap[i]);
        now->addLayout(cell);
    }
    auto *wrap = new QWidget;
    wrap->setLayout(now);
    lay->addWidget(wrap, 0, Qt::AlignCenter);
    lay->addStretch();
    return f;
}

QWidget *MainWindow::buildFooter() {
    auto *f = new QFrame;
    f->setObjectName(QStringLiteral("Footer"));
    auto *lay = new QHBoxLayout(f);
    lay->setContentsMargins(20, 10, 20, 10);
    lay->setSpacing(10);
    auto *lbl = label(QStringLiteral("Muted"));
    lbl->setText(QStringLiteral("Update every"));
    lay->addWidget(lbl);
    m_interval = new QComboBox;
    m_interval->addItem(QStringLiteral("0.5 s"), 500);
    m_interval->addItem(QStringLiteral("1 s"), 1000);
    m_interval->addItem(QStringLiteral("2 s"), 2000);
    m_interval->addItem(QStringLiteral("5 s"), 5000);
    m_interval->setCurrentIndex(1);
    connect(m_interval, &QComboBox::currentIndexChanged, this,
            &MainWindow::onIntervalChanged);
    lay->addWidget(m_interval);
    lay->addStretch();
    auto *reset = new QPushButton(QStringLiteral("Reset to defaults"));
    reset->setObjectName(QStringLiteral("Ghost"));
    reset->setCursor(Qt::PointingHandCursor);
    connect(reset, &QPushButton::clicked, this, &MainWindow::onResetDefaults);
    lay->addWidget(reset);
    auto *load = new QPushButton(QStringLiteral("Load profile…"));
    load->setObjectName(QStringLiteral("Ghost"));
    load->setCursor(Qt::PointingHandCursor);
    connect(load, &QPushButton::clicked, this, &MainWindow::onLoadProfile);
    lay->addWidget(load);
    auto *save = new QPushButton(QStringLiteral("Save profile"));
    save->setObjectName(QStringLiteral("Primary"));
    save->setCursor(Qt::PointingHandCursor);
    connect(save, &QPushButton::clicked, this, &MainWindow::onSaveProfile);
    lay->addWidget(save);
    return f;
}

// ---------------------------------------------------------------- actions
void MainWindow::onThemeToggle() {
    applyTheme(!m_dark);
    QSettings(QStringLiteral("StrixFans"), QStringLiteral("StrixFans"))
        .setValue(QStringLiteral("dark"), !m_dark);
}

void MainWindow::applyTheme(bool dark) {
    m_dark = dark;
    qApp->setStyleSheet(theme::qss(dark));
    m_themeBtn->setText(dark ? QStringLiteral("☀") : QStringLiteral("☾"));
    m_curve->setDark(dark);
    m_spark->setDark(dark);
}

void MainWindow::onFanSelected(int fan) {
    m_selected = fan;
    for (int f = 1; f <= 3; ++f) m_rows[f]->setSelected(f == fan);
    m_curve->setFan(fan);
    m_fanTitle->setText(Backend::kFanNames[fan]);
    if (m_hasSnap) {
        const FanState &st = m_snap.fans[fan];
        m_modeSeg->setValueSilent(st.mode);
        showView(st.mode);
        if (st.mode == QLatin1String("curve")) reloadCurves();
    }
}

void MainWindow::showView(const QString &mode) {
    int idx = 0;
    if (mode == QLatin1String("fixed")) idx = 1;
    if (mode == QLatin1String("curve")) idx = 2;
    m_stack->setCurrentIndex(idx);
    m_fanSub->setText(mode == QLatin1String("auto")
                          ? QStringLiteral("Auto mode · EC-controlled")
                          : (mode == QLatin1String("fixed")
                                 ? QStringLiteral("Fixed mode · manual duty")
                                 : QStringLiteral("Curve mode · EC-controlled")));
}

void MainWindow::onModeChanged(const QString &mode) {
    try {
        m_backend->setMode(m_selected, mode);
    } catch (const SysfsError &e) {
        warn(e.message);
        return;
    }
    showView(mode);
    if (mode == QLatin1String("curve")) reloadCurves();
}

void MainWindow::reloadCurves() {
    try {
        const QVector<int> up = m_backend->readCurve(m_selected, QStringLiteral("rampup"));
        const QVector<int> down =
            m_backend->readCurve(m_selected, QStringLiteral("rampdown"));
        m_curve->setCurves(up, down, m_hasSnap ? m_snap.temp : -1);
    } catch (const SysfsError &) {
        return;
    }
    rebuildSteps();
}

void MainWindow::rebuildSteps() {
    QLayoutItem *item;
    while ((item = m_steps->takeAt(0)) != nullptr) {
        if (QWidget *w = item->widget()) w->deleteLater();
        delete item;
    }
    for (int i = 0; i < m_curve->up().size(); ++i) {
        auto *chip = label(QStringLiteral("Step"));
        chip->setText(QStringLiteral("L%1  %2°C → %3%")
                          .arg(i + 1)
                          .arg(m_curve->up()[i])
                          .arg(Backend::kLevelPct[i + 1]));
        m_steps->addWidget(chip);
    }
    m_steps->addStretch();
}

void MainWindow::onCurveDrag(int fan, const QString &which, const QVector<int> &vals) {
    m_backend->scheduleCurve(fan, which, vals);
    rebuildSteps();
}

void MainWindow::onCurveEditEnd(bool editing) {
    if (!editing) {
        try {
            m_backend->flushCurves();
        } catch (const SysfsError &e) {
            warn(e.message);
        }
    }
}

void MainWindow::onSliderChanged(int level) { applyLevel(level, true); }

void MainWindow::applyLevel(int level, bool write) {
    m_fixedBig->setText(QStringLiteral("%1%").arg(Backend::kLevelPct[level]));
    m_fixedLvl->setText(QStringLiteral("Level %1 of 5").arg(level));
    for (int i = 0; i < m_ticks.size(); ++i) {
        m_ticks[i]->setProperty("on", i == level);
        m_ticks[i]->style()->unpolish(m_ticks[i]);
        m_ticks[i]->style()->polish(m_ticks[i]);
    }
    if (write) {
        try {
            m_backend->setLevel(m_selected, level);
        } catch (const SysfsError &e) {
            warn(e.message);
        }
    }
}

void MainWindow::onPowerChanged(const QString &mode) {
    try {
        m_backend->setPowerMode(mode);
    } catch (const SysfsError &e) {
        warn(e.message);
    }
}

void MainWindow::onIntervalChanged(int index) {
    m_timer->start(m_interval->itemData(index).toInt());
    poll();
}

void MainWindow::onResetDefaults() {
    if (!m_backend->available()) return;
    for (int f = 1; f <= 3; ++f) {
        try {
            m_backend->setCurve(f, QStringLiteral("rampup"), kDefaultCurves[f], 0);
            m_backend->setCurve(f, QStringLiteral("rampdown"), kDefaultDown[f], 0);
        } catch (const SysfsError &e) {
            warn(e.message);
        }
    }
    reloadCurves();
}

void MainWindow::onSaveProfile() {
    const QString path = QFileDialog::getSaveFileName(
        this, QStringLiteral("Save profile"), defaultProfilePath(),
        QStringLiteral("JSON (*.json)"));
    if (path.isEmpty()) return;
    QJsonObject fans;
    for (int f = 1; f <= 3; ++f) {
        QJsonObject fd;
        fd.insert(QStringLiteral("mode"), m_snap.fans[f].mode);
        fd.insert(QStringLiteral("level"), m_snap.fans[f].level);
        try {
            QJsonArray arr;
            for (int v : m_backend->readCurve(f, QStringLiteral("rampup")))
                arr.append(v);
            fd.insert(QStringLiteral("rampup"), arr);
            QJsonArray arr2;
            for (int v : m_backend->readCurve(f, QStringLiteral("rampdown")))
                arr2.append(v);
            fd.insert(QStringLiteral("rampdown"), arr2);
        } catch (const SysfsError &) {
        }
        fans.insert(QString::number(f), fd);
    }
    QJsonObject data;
    data.insert(QStringLiteral("version"), 1);
    data.insert(QStringLiteral("power_mode"), m_snap.powerMode);
    data.insert(QStringLiteral("fans"), fans);
    try {
        saveProfile(path, data);
        statusBar()->showMessage(QStringLiteral("Profile saved to %1").arg(path), 3000);
    } catch (const std::exception &e) {
        warn(QString::fromUtf8(e.what()));
    }
}

void MainWindow::onLoadProfile() {
    const QString path = QFileDialog::getOpenFileName(
        this, QStringLiteral("Load profile"), QFileInfo(defaultProfilePath()).absolutePath(),
        QStringLiteral("JSON (*.json)"));
    if (path.isEmpty()) return;
    QJsonObject data;
    try {
        data = loadProfile(path);
    } catch (const std::exception &e) {
        warn(QString::fromUtf8(e.what()));
        return;
    }
    try {
        if (data.contains(QStringLiteral("power_mode")))
            m_backend->setPowerMode(data.value(QStringLiteral("power_mode")).toString());
        const QJsonObject fans = data.value(QStringLiteral("fans")).toObject();
        for (int f = 1; f <= 3; ++f) {
            const QJsonObject fd = fans.value(QString::number(f)).toObject();
            if (fd.isEmpty()) continue;
            m_backend->setCurve(f, QStringLiteral("rampup"),
                                toIntVector(fd.value(QStringLiteral("rampup")).toArray()),
                                0);
            m_backend->setCurve(f, QStringLiteral("rampdown"),
                                toIntVector(fd.value(QStringLiteral("rampdown")).toArray()),
                                0);
            const QString mode = fd.value(QStringLiteral("mode")).toString();
            for (const char *m : Backend::kModes)
                if (*m && mode == QLatin1String(m)) m_backend->setMode(f, mode);
            if (fd.contains(QStringLiteral("level")))
                m_backend->setLevel(f, fd.value(QStringLiteral("level")).toInt());
        }
    } catch (const SysfsError &e) {
        warn(e.message);
        return;
    }
    poll();
    reloadCurves();
    statusBar()->showMessage(QStringLiteral("Profile loaded from %1").arg(path), 3000);
}

void MainWindow::warn(const QString &message) {
    QMessageBox::warning(this, QStringLiteral("Strix Fans"), message);
}

// ---------------------------------------------------------------- polling
void MainWindow::poll() {
    try {
        m_snap = m_backend->snapshot();
    } catch (const SysfsError &) {
        m_pill->setText(QStringLiteral("● Driver not loaded"));
        return;
    }
    m_hasSnap = true;
    m_pill->setText(QStringLiteral("● Driver active"));
    m_history.append(m_snap.temp);
    m_spark->setData(m_history);
    m_tempBig->setText(QString::number(m_snap.temp));
    m_tempMm->setText(QStringLiteral("min %1° · max %2°").arg(m_snap.tempMin).arg(m_snap.tempMax));
    m_powerSeg->setValueSilent(m_snap.powerMode);
    {
        int pidx = 2;
        if (m_snap.powerMode == QLatin1String("quiet")) pidx = 1;
        if (m_snap.powerMode == QLatin1String("performance")) pidx = 3;
        m_powerDesc->setText(QString::fromUtf8(kPowerDesc[pidx]));
    }
    const FanState &st = m_snap.fans[m_selected];
    for (int f = 1; f <= 3; ++f) {
        m_rows[f]->setRpm(m_snap.fans[f].rpm);
        m_rows[f]->setMode(m_snap.fans[f].mode);
    }
    m_modeSeg->setValueSilent(st.mode);
    {
        const QString mode = st.mode;
        const int want = mode == QLatin1String("fixed") ? 1
                       : (mode == QLatin1String("curve") ? 2 : 0);
        if (m_stack->currentIndex() != want) showView(mode);
    }
    m_rpmBig->setText(QLocale(QLocale::English).toString(st.rpm));
    m_rpmSt->setText(QStringLiteral("level %1 · %2% duty").arg(st.level)
                         .arg(Backend::kLevelPct[st.level]));
    if (m_stack->currentIndex() == 2) {
        m_curve->setCurves(m_curve->up(), m_curve->down(), m_snap.temp);
        if (!m_steps->count()) rebuildSteps();
    } else if (m_stack->currentIndex() == 1) {
        m_slider->blockSignals(true);
        m_slider->setValue(st.level);
        m_slider->blockSignals(false);
        applyLevel(st.level, false);
    } else {
        m_autoVal[0]->setText(QStringLiteral("%1°C").arg(m_snap.temp));
        m_autoCap[0]->setText(QStringLiteral("CPU temp"));
        m_autoVal[1]->setText(QLocale(QLocale::English).toString(st.rpm));
        m_autoCap[1]->setText(QStringLiteral("RPM"));
        m_autoVal[2]->setText(QStringLiteral("Level %1").arg(st.level));
        m_autoCap[2]->setText(QStringLiteral("Effective"));
    }
}

}  // namespace strixfans