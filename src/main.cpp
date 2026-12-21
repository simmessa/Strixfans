#include <QApplication>
#include <QDir>
#include <QFile>
#include <QGuiApplication>
#include <QMessageBox>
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
    "DISPLAY",      "XAUTHORITY",    "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR",
    "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "STRIXFANS_SYSFS",
    "QT_QPA_PLATFORM", "QT_QPA_PLATFORMTHEME", "QT_PLUGIN_PATH",
    "LD_LIBRARY_PATH", "LANG", "LC_ALL"};

QString selfPath() {
    return QString::fromUtf8(
        QFile(QStringLiteral("/proc/self/exe")).symLinkTarget().toUtf8().constData());
}

// 0 = running as root (or nothing to do), <0 = elevation failed; the
// caller shows a dialog instead of dying silently.
int relaunchRoot() {
    if (geteuid() == 0) return 0;
    if (qEnvironmentVariableIsSet("STRIXFANS_NO_PKEXEC")) {
        qWarning("Strix Fans needs root to write the EC sysfs; run: sudo strix-fans");
        return -1;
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
        return -2;
    }
    // stay alive while the elevated child runs; propagate a visible error
    // if the user cancelled the polkit prompt or the child failed to start
    proc.waitForFinished(-1);
    const int code = proc.exitStatus() == QProcess::NormalExit ? proc.exitCode() : -3;
    if (code != 0) qWarning("elevated Strix Fans exited with %d", code);
    return code == 0 ? 0 : -3;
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
    }

    QApplication app(argc, argv);

    if (!screenshot) {
        const int rc = relaunchRoot();
        if (rc != 0) {
            QString why = QStringLiteral(
                "Strix Fans needs root access to write the EC fan-control "
                "sysfs, but elevation failed.");
            if (rc == -2) {
                why = QStringLiteral(
                    "pkexec was not found. Run Strix Fans from a terminal "
                    "with:  sudo strix-fans");
            } else if (rc == -1) {
                why = QStringLiteral(
                    "pkexec is unavailable in this session. Run Strix Fans "
                    "from a terminal with:  sudo strix-fans");
            } else if (rc == -3) {
                why = QStringLiteral(
                    "The polkit prompt was cancelled or failed. Re-launching "
                    "and approving the authentication prompt is required.");
            }
            if (QGuiApplication::platformName() == QLatin1String("offscreen")) {
                qWarning("%s", qUtf8Printable(why));
            } else {
                // modal: blocks until the user dismisses it, then exit
                QMessageBox::critical(nullptr, QStringLiteral("Strix Fans"), why);
            }
            return 1;
        }
    }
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