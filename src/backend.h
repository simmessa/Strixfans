#pragma once
#include <QMap>
#include <QPair>
#include <QString>
#include <QTimer>
#include <QVector>
#include <array>

namespace strixfans {

struct SysfsError {
    QString message;
};

struct FanState {
    int rpm = 0;
    QString mode = QStringLiteral("auto");
    int level = 0;
    QVector<int> rampup{60, 70, 83, 95, 97};
    QVector<int> rampdown{40, 50, 80, 94, 96};
};

struct Snapshot {
    int temp = 0;
    int tempMin = 0;
    int tempMax = 0;
    QString powerMode = QStringLiteral("balanced");
    std::array<FanState, 4> fans{};  // [1..3]
};

class Backend {
public:
    explicit Backend(const QString &base = QString());

    bool available() const;
    QString base() const { return m_base; }

    Snapshot snapshot();
    QVector<int> readCurve(int fan, const QString &which);

    void setPowerMode(const QString &mode);
    void setMode(int fan, const QString &mode);
    void setLevel(int fan, int level);
    void setCurve(int fan, const QString &which, const QVector<int> &vals, int lo = 30);
    void scheduleCurve(int fan, const QString &which, const QVector<int> &vals);
    void flushCurves();

    static QVector<int> parseCurve(QString text);
    static QString formatCurve(const QVector<int> &vals);
    static QVector<int> constrainCurve(const QVector<int> &vals, int lo = 30, int hi = 100);

    static constexpr std::array<const char *, 4> kFanNames = {
        "", "CPU Fan 1", "CPU Fan 2", "System Fan"};
    static constexpr std::array<const char *, 4> kModes = {"", "auto", "fixed", "curve"};
    static constexpr std::array<const char *, 4> kPowerModes = {"", "quiet", "balanced", "performance"};
    static constexpr std::array<int, 6> kLevelPct = {0, 20, 40, 60, 80, 100};

private:
    QString m_base;
    struct Key {
        int fan;
        QString which;
        bool operator<(const Key &o) const {
            if (fan != o.fan) return fan < o.fan;
            return which < o.which;
        }
    };
    QMap<Key, QTimer *> m_timers;
    QMap<Key, QVector<int>> m_pending;

    QString path(const QStringList &parts) const;
    QString read(const QStringList &parts) const;
    void write(const QString &value, const QStringList &parts) const;
};

}  // namespace strixfans