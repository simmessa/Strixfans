#include <QApplication>
#include <QDir>
#include <QFile>
#include <QProcess>
#include <QProcessEnvironment>
#include <QSettings>
#include <QString>
#include <QStringList>
#include <QTimer>
#include <unistd.h>

#include "backend.h"
#include "mainwindow.h"

namespace {

constexpr const char *kPassThrough[] = {
    "DISPLAY",     "XAUTHORITY",    "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR",
    "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "STRIXFANS_SYSFS",
    "QT_QPA_PLATFORM", "QT_QPA_PLATFORMTHEME", "LANG", "LC_ALL"};

QString selfPath() {
    return QString::fromUtf8(
        QFile(QStringLiteral("/proc/self/exe")).symLinkTarget().toUtf8().constData());
}

void relaunchRoot() {
    if (geteuid() == 0) return;
    if (qEnvironmentVariableIsSet("STRIXFANS_NO_PKEXEC")) {
        qWarning("Strix Fans needs root to write the EC sysfs; run: sudo strix-fans");
        ::exit(1);
    }
    const QProcessEnvironment sys = QProcessEnvironment::systemEnvironment();
    QProcessEnvironment env;
    for (const char *var : kPassThrough) {
        const QString name = QString::fromLatin1(var);
        if (sys.contains(name)) env.insert(name, sys.value(name));
    }
    env.insert(QStringLiteral("STRIXFANS_NO_PKEXEC"), QStringLiteral("1"));
    env.insert(QStringLiteral("STRIXFANS_USER_HOME"), QDir::homePath());
    QProcess proc;
    proc.setProcessEnvironment(env);
    proc.start(QStringLiteral("pkexec"), QStringList{selfPath()});
    if (!proc.waitForStarted(3000)) {
        qWarning("pkexec not found; run Strix Fans with: sudo strix-fans");
        ::exit(1);
    }
    ::exit(0);
}

}  // namespace

int main(int argc, char **argv) {
    bool screenshot = false;
    QString outPath;
    for (int i = 1; i < argc; ++i) {
        const QString a = QString::fromLocal8Bit(argv[i]);
        if (a == QLatin1String("--screenshot") && i + 1 < argc) {
            screenshot = true;
            outPath = QString::fromLocal8Bit(argv[++i]);
        }
    }

    if (screenshot) {
        qputenv("QT_QPA_PLATFORM", "offscreen");
    } else {
        relaunchRoot();
    }

    QApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("Strix Fans"));
    app.setOrganizationName(QStringLiteral("StrixFans"));

    strixfans::Backend backend;
    const bool dark = QSettings(QStringLiteral("StrixFans"), QStringLiteral("StrixFans"))
                          .value(QStringLiteral("dark"), false)
                          .toBool();
    strixfans::MainWindow win(&backend);
    win.applyTheme(dark);
    win.show();

    if (screenshot) {
        QTimer::singleShot(400, [&app, &win, outPath]() {
            win.poll();
            win.grab().save(outPath);
            app.quit();
        });
    }
    return app.exec();
}