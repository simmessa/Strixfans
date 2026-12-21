#include "profile.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QStandardPaths>
#include <stdexcept>

namespace strixfans {

void saveProfile(const QString &path, const QJsonObject &data) {
    const QFileInfo info(path);
    QDir().mkpath(info.absolutePath());
    QFile f(path);
    if (!f.open(QIODevice::WriteOnly))
        throw std::runtime_error(qPrintable(f.errorString()));
    f.write(QJsonDocument(data).toJson(QJsonDocument::Indented));
}

QJsonObject loadProfile(const QString &path) {
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly))
        throw std::runtime_error(qPrintable(f.errorString()));
    QJsonParseError err;
    const QJsonDocument doc = QJsonDocument::fromJson(f.readAll(), &err);
    if (err.error != QJsonParseError::NoError || !doc.isObject())
        throw std::runtime_error("profile must be a JSON object");
    return doc.object();
}

QString defaultProfilePath() {
    return QStandardPaths::writableLocation(QStandardPaths::AppConfigLocation) +
           QStringLiteral("/profile.json");
}

}  // namespace strixfans