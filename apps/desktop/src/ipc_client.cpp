#include "ipc_client.h"

#include <QJsonDocument>
#include <QLocalSocket>
#include <QProcessEnvironment>

QString DaemonIpcClient::socketPath() {
#ifdef Q_OS_WIN
    return QStringLiteral("\\\\.\\pipe\\safefold");
#else
    const QString runtimeDir = QProcessEnvironment::systemEnvironment().value("XDG_RUNTIME_DIR", "/tmp");
    return runtimeDir + "/safefold/daemon.sock";
#endif
}

IpcResult DaemonIpcClient::call(const QString &method, const QJsonObject &params, int timeoutMs) {
    IpcResult result;
    QLocalSocket socket;
    socket.connectToServer(socketPath());
    if (!socket.waitForConnected(1500)) {
        result.errorMessage = "Background sync service is not running. Start it with `safefold daemon` or enable the user service.";
        return result;
    }

    QJsonObject req;
    req["method"] = method;
    if (!params.isEmpty()) {
        req["params"] = params;
    }

    QByteArray payload = QJsonDocument(req).toJson(QJsonDocument::Compact);
    payload.append('\n');

    socket.write(payload);
    if (!socket.waitForBytesWritten(timeoutMs)) {
        result.errorMessage = "Timed out sending request to background service.";
        return result;
    }

    QByteArray responseBytes;
    while (!responseBytes.contains('\n')) {
        if (!socket.waitForReadyRead(timeoutMs)) {
            result.errorMessage = "Timed out waiting for background service response.";
            return result;
        }
        responseBytes.append(socket.readAll());
    }

    const int nl = responseBytes.indexOf('\n');
    const QByteArray line = responseBytes.left(nl);
    const QJsonDocument doc = QJsonDocument::fromJson(line);
    if (!doc.isObject()) {
        result.errorMessage = "Received invalid response from background service.";
        return result;
    }

    const QJsonObject obj = doc.object();
    result.status = obj.value("status").toString();
    result.data = obj.value("data");
    if (result.status == "error") {
        result.ok = false;
        result.errorMessage = result.data.toString("Unknown error");
    } else {
        result.ok = true;
    }
    return result;
}
