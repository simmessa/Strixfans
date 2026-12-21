#pragma once
#include <QString>

namespace strixfans {

class Autostart {
public:
    explicit Autostart(const QString &home = QString());

    bool isInstalled() const;
    QString install() const;
    bool remove() const;

    static QString invokerHome();
    static QString launcherCommand();

private:
    QString m_dir;
};

}  // namespace strixfans