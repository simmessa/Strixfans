#pragma once
#include <QJsonObject>
#include <QString>

namespace strixfans {

void saveProfile(const QString &path, const QJsonObject &data);
QJsonObject loadProfile(const QString &path);
QString defaultProfilePath();

}  // namespace strixfans