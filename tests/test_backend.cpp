#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QTextStream>
#include <QTimer>
#include <QVector>

#include "../src/backend.h"

using namespace strixfans;

static int g_failures = 0;

#define CHECK(cond)                                                            \
    do {                                                                       \
        if (!(cond)) {                                                         \
            qWarning("FAIL %s:%d: %s", __FILE__, __LINE__, #cond);             \
            ++g_failures;                                                      \
        }                                                                      \
    } while (0)

static void write_file(const QString &path, const QString &text) {
    QFile f(path);
    f.open(QIODevice::WriteOnly | QIODevice::Text);
    QTextStream(&f) << text;
}

static QString read_file(const QString &path) {
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly)) return QString();
    return QString::fromUtf8(f.readAll()).trimmed();
}

static void make_fake(const QString &base) {
    QDir().mkpath(base + "/temp1");
    QDir().mkpath(base + "/apu");
    write_file(base + "/temp1/temp", "62\n");
    write_file(base + "/temp1/min", "38\n");
    write_file(base + "/temp1/max", "84\n");
    write_file(base + "/apu/power_mode", "balanced\n");
    const int rpms[3] = {2450, 2380, 1120};
    for (int f = 1; f <= 3; ++f) {
        QDir().mkpath(base + QString("/fan%1").arg(f));
        write_file(base + QString("/fan%1/rpm").arg(f), QString::number(rpms[f - 1]) + "\n");
        write_file(base + QString("/fan%1/mode").arg(f), f == 3 ? "auto\n" : "curve\n");
        write_file(base + QString("/fan%1/level").arg(f), "1\n");
        write_file(base + QString("/fan%1/rampup_curve").arg(f), "60,70,83,95,97\n");
        write_file(base + QString("/fan%1/rampdown_curve").arg(f), "40,50,80,94,96\n");
    }
}

int main(int argc, char **argv) {
    QCoreApplication app(argc, argv);

    // pure logic
    CHECK(Backend::parseCurve("60,70,83,95,97") == QVector<int>({60, 70, 83, 95, 97}));
    CHECK(Backend::formatCurve({60, 70, 83, 95, 97}) == "60,70,83,95,97");
    CHECK(Backend::constrainCurve({95, 10, 10, 10, 10}) ==
          QVector<int>({95, 96, 97, 98, 99}));  // strictly increasing, clamped
    CHECK(Backend::constrainCurve({0, 1, 2, 3, 200}) == QVector<int>({30, 31, 32, 33, 100}));

    QTemporaryDir tmp;
    const QString base = tmp.path() + "/sys";
    make_fake(base);
    Backend b(base);

    CHECK(b.available());
    Snapshot s = b.snapshot();
    CHECK(s.temp == 62);
    CHECK(s.tempMin == 38);
    CHECK(s.tempMax == 84);
    CHECK(s.powerMode == "balanced");
    CHECK(s.fans[1].rpm == 2450);
    CHECK(s.fans[1].mode == "curve");
    CHECK(s.fans[3].mode == "auto");

    b.setMode(1, "fixed");
    CHECK(read_file(base + "/fan1/mode") == "fixed");
    b.setLevel(2, 4);
    CHECK(read_file(base + "/fan2/level") == "4");
    b.setCurve(1, "rampup", {55, 65, 75, 85, 95});
    CHECK(read_file(base + "/fan1/rampup_curve") == "55,65,75,85,95");
    b.setPowerMode("quiet");
    CHECK(read_file(base + "/apu/power_mode") == "quiet");

    bool threw = false;
    try {
        b.setPowerMode("turbo");
    } catch (const SysfsError &) {
        threw = true;
    }
    CHECK(threw);
    threw = false;
    try {
        b.setLevel(1, 9);
    } catch (const SysfsError &) {
        threw = true;
    }
    CHECK(threw);

    // debounce: last edit within the window wins
    b.scheduleCurve(1, "rampup", {61, 71, 81, 91, 96});
    b.scheduleCurve(1, "rampup", {62, 72, 82, 92, 97});
    QEventLoop loop;
    QTimer::singleShot(700, &loop, &QEventLoop::quit);
    loop.exec();
    CHECK(read_file(base + "/fan1/rampup_curve") == "62,72,82,92,97");

    // flush writes pending immediately
    b.scheduleCurve(1, "rampdown", {41, 51, 81, 93, 95});
    b.flushCurves();
    CHECK(read_file(base + "/fan1/rampdown_curve") == "41,51,81,93,95");

    if (g_failures == 0) {
        qInfo("all backend tests passed");
        return 0;
    }
    qWarning("%d failures", g_failures);
    return 1;
}