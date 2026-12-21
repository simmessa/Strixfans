#include "autostart.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QTextStream>
#include <pwd.h>
#include <unistd.h>

namespace strixfans {

namespace {
const char *kTemplate = R"DT([Desktop Entry]
Type=Application
Name=Strix Fans
GenericName=Fan Control
Comment=Fan, curve and power-mode control for ec_su_axb35
Exec=%1
Terminal=false
X-GNOME-Autostart-enabled=true
)DT";
}

QString Autostart::invokerHome() {
    QByteArray env = qgetenv("STRIXFANS_USER_HOME");
    if (!env.isEmpty()) return QString::fromUtf8(env);
    QByteArray sudoUser = qgetenv("SUDO_USER");
    if (sudoUser.isEmpty()) sudoUser = qgetenv("PKEXEC_UID_USER");
    if (!sudoUser.isEmpty()) {
        if (const passwd *pw = getpwnam(sudoUser.constData()))
            return QString::fromUtf8(pw->pw_dir);
    }
    return QString::fromUtf8(getpwuid(getuid())->pw_dir);
}

QString Autostart::launcherCommand() {
    const QByteArray appimage = qgetenv("APPIMAGE");
    if (!appimage.isEmpty())
        return QStringLiteral("\"%1\"").arg(QString::fromUtf8(appimage));
    const QFileInfo wrapper(QStringLiteral("/usr/local/bin/strix-fans"));
    if (wrapper.exists())
        return wrapper.absoluteFilePath();
    return QStringLiteral("\"%1\"").arg(QCoreApplication::applicationFilePath());
}

Autostart::Autostart(const QString &home)
    : m_dir(home.isEmpty() ? invokerHome() + QStringLiteral("/.config/autostart")
                           : home + QStringLiteral("/.config/autostart")) {}

bool Autostart::isInstalled() const {
    return QFileInfo(m_dir + QStringLiteral("/strix-fans.desktop")).exists();
}

QString Autostart::install() const {
    QDir().mkpath(m_dir);
    const QString path = m_dir + QStringLiteral("/strix-fans.desktop");
    QFile f(path);
    if (!f.open(QIODevice::WriteOnly | QIODevice::Text))
        return QString();
    QTextStream(&f) << QString::fromUtf8(kTemplate).arg(launcherCommand());
    return path;
}

bool Autostart::remove() const {
    return QFile::remove(m_dir + QStringLiteral("/strix-fans.desktop"));
}

}  // namespace strixfans