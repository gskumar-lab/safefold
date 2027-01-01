#pragma once

#include <QJsonArray>
#include <QJsonObject>
#include <QString>

struct IpcResult {
    bool ok = false;
    QString status;
    QJsonValue data;
    QString errorMessage;
};

class DaemonIpcClient {
public:
    static QString socketPath();
    static IpcResult call(const QString &method, const QJsonObject &params = QJsonObject(), int timeoutMs = 8000);
};
