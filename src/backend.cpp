#include "backend.h"

#include <QObject>

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QTimer>
#include <QStringList>
#include <algorithm>
#include <cstdlib>

namespace strixfans {

Backend::Backend(const QString &base) {
    QString b = base;
    if (b.isEmpty()) {
        const char *env = std::getenv("STRIXFANS_SYSFS");
        if (env) b = QString::fromUtf8(env);
    }
    if (b.isEmpty()) b = QStringLiteral("/sys/class/ec_su_axb35");
    m_base = b;
}

bool Backend::available() const { return QFileInfo(m_base).isDir(); }

QString Backend::path(const QStringList &parts) const {
    return QDir(m_base).absoluteFilePath(parts.join(QLatin1Char('/')));
}

QString Backend::read(const QStringList &parts) const {
    QFile f(path(parts));
    if (!f.open(QIODevice::ReadOnly | QIODevice::Text))
        throw SysfsError{QString("cannot read %1: %2").arg(f.fileName(), f.errorString())};
    return QString::fromUtf8(f.readAll()).trimmed();
}

void Backend::write(const QString &value, const QStringList &parts) const {
    QFile f(path(parts));
    if (!f.open(QIODevice::WriteOnly | QIODevice::Text))
        throw SysfsError{QString("cannot write %1: %2").arg(f.fileName(), f.errorString())};
    f.write(value.toUtf8());
}

QVector<int> Backend::parseCurve(QString text) {
    const QStringList parts =
        text.replace(QLatin1Char('\n'), QLatin1Char(' '))
            .split(QLatin1Char(','), Qt::SkipEmptyParts);
    QVector<int> vals;
    vals.reserve(parts.size());
    for (const QString &p : parts) vals.append(p.trimmed().toInt());
    if (vals.size() != 5)
        throw SysfsError{QString("curve must have 5 values, got %1: '%2'")
                             .arg(vals.size())
                             .arg(text)};
    return vals;
}

QString Backend::formatCurve(const QVector<int> &vals) {
    QStringList parts;
    for (int v : vals) parts.append(QString::number(v));
    return parts.join(QLatin1Char(','));
}

QVector<int> Backend::constrainCurve(const QVector<int> &vals, int lo, int hi) {
    QVector<int> v = vals;
    for (int &x : v) x = std::clamp(x, lo, hi);
    for (int i = 1; i < v.size(); ++i) v[i] = std::max(v[i], v[i - 1] + 1);
    for (int i = v.size() - 2; i >= 0; --i) v[i] = std::min(v[i], v[i + 1] - 1);
    return v;
}

Snapshot Backend::snapshot() {
    Snapshot s;
    s.temp = read({QStringLiteral("temp1"), QStringLiteral("temp")}).toInt();
    s.tempMin = read({QStringLiteral("temp1"), QStringLiteral("min")}).toInt();
    s.tempMax = read({QStringLiteral("temp1"), QStringLiteral("max")}).toInt();
    s.powerMode = read({QStringLiteral("apu"), QStringLiteral("power_mode")});
    for (int f = 1; f <= 3; ++f) {
        FanState &st = s.fans[f];
        st.rpm = read({QStringLiteral("fan%1").arg(f), QStringLiteral("rpm")}).toInt();
        st.mode = read({QStringLiteral("fan%1").arg(f), QStringLiteral("mode")});
        st.level = read({QStringLiteral("fan%1").arg(f), QStringLiteral("level")}).toInt();
    }
    return s;
}

QVector<int> Backend::readCurve(int fan, const QString &which) {
    return parseCurve(read({QStringLiteral("fan%1").arg(fan), which + QStringLiteral("_curve")}));
}

void Backend::setPowerMode(const QString &mode) {
    for (const char *m : kPowerModes) {
        if (*m && mode == QLatin1String(m)) {
            write(mode, {QStringLiteral("apu"), QStringLiteral("power_mode")});
            return;
        }
    }
    throw SysfsError{QString("bad power mode '%1'").arg(mode)};
}

void Backend::setMode(int fan, const QString &mode) {
    for (const char *m : kModes) {
        if (*m && mode == QLatin1String(m)) {
            write(mode, {QStringLiteral("fan%1").arg(fan), QStringLiteral("mode")});
            return;
        }
    }
    throw SysfsError{QString("bad fan mode '%1'").arg(mode)};
}

void Backend::setLevel(int fan, int level) {
    if (level < 0 || level > 5)
        throw SysfsError{QString("bad fan level %1").arg(level)};
    write(QString::number(level), {QStringLiteral("fan%1").arg(fan), QStringLiteral("level")});
}

void Backend::setCurve(int fan, const QString &which, const QVector<int> &vals, int lo) {
    if (which != QLatin1String("rampup") && which != QLatin1String("rampdown"))
        throw SysfsError{QString("bad curve '%1'").arg(which)};
    write(formatCurve(constrainCurve(vals, lo)),
          {QStringLiteral("fan%1").arg(fan), which + QStringLiteral("_curve")});
}

void Backend::scheduleCurve(int fan, const QString &which, const QVector<int> &vals) {
    const Key key{fan, which};
    m_pending[key] = constrainCurve(vals);
    QTimer *t = m_timers.value(key);
    if (!t) {
        t = new QTimer;
        t->setSingleShot(true);
        t->setInterval(400);
        QObject::connect(t, &QTimer::timeout, [this, key]() {
            m_timers.remove(key);
            const QVector<int> vals = m_pending.take(key);
            if (!vals.isEmpty())
                setCurve(key.fan, key.which, vals);
        });
        m_timers.insert(key, t);
    }
    t->start();  // restarts: only the last edit within the window lands
}

void Backend::flushCurves() {
    auto pending = m_pending;
    m_pending.clear();
    for (auto *t : m_timers) t->stop();
    for (auto it = pending.cbegin(); it != pending.cend(); ++it)
        setCurve(it.key().fan, it.key().which, it.value());
}

}  // namespace strixfans