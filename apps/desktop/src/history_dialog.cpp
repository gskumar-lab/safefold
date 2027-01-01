#include "history_dialog.h"
#include "ipc_client.h"

#include <QHBoxLayout>
#include <QJsonObject>
#include <QLabel>
#include <QMessageBox>
#include <QPushButton>
#include <QVBoxLayout>

HistoryDialog::HistoryDialog(const QString &folderId, const QString &folderName, QWidget *parent)
    : QDialog(parent), m_folderId(folderId) {
    setWindowTitle("Past Versions & Deleted Files — " + folderName);
    resize(660, 460);

    auto *root = new QVBoxLayout(this);
    auto *tabs = new QTabWidget();

    auto *historyTab = new QWidget();
    auto *hLayout = new QVBoxLayout(historyTab);
    m_historyList = new QListWidget();
    hLayout->addWidget(new QLabel("Recent saved snapshots:"));
    hLayout->addWidget(m_historyList, 1);
    tabs->addTab(historyTab, "Past Versions");

    auto *deletedTab = new QWidget();
    auto *dLayout = new QVBoxLayout(deletedTab);
    m_deletedList = new QListWidget();
    dLayout->addWidget(new QLabel("Files deleted recently (select one to bring it back):"));
    dLayout->addWidget(m_deletedList, 1);

    auto *dActions = new QHBoxLayout();
    dActions->addStretch();
    auto *restoreBtn = new QPushButton("Restore Selected File");
    connect(restoreBtn, &QPushButton::clicked, this, &HistoryDialog::restoreSelectedDeleted);
    dActions->addWidget(restoreBtn);
    dLayout->addLayout(dActions);

    tabs->addTab(deletedTab, "Deleted Files");
    root->addWidget(tabs, 1);

    auto *footer = new QHBoxLayout();
    footer->addStretch();
    auto *closeBtn = new QPushButton("Close");
    connect(closeBtn, &QPushButton::clicked, this, &QDialog::accept);
    footer->addWidget(closeBtn);
    root->addLayout(footer);

    loadHistory();
    loadDeleted();
}

void HistoryDialog::loadHistory() {
    m_historyList->clear();
    QJsonObject params;
    params["folder_id"] = m_folderId;
    params["limit"] = 25;
    const IpcResult res = DaemonIpcClient::call("list_history", params);
    if (!res.ok) {
        return;
    }
    for (const auto &item : res.data.toArray()) {
        const QJsonObject obj = item.toObject();
        m_historyList->addItem(
            obj.value("timestamp_utc").toString().left(16) + "  •  " +
            obj.value("summary").toString());
    }
}

void HistoryDialog::loadDeleted() {
    m_deletedList->clear();
    QJsonObject params;
    params["folder_id"] = m_folderId;
    params["limit"] = 40;
    const IpcResult res = DaemonIpcClient::call("list_deleted", params);
    if (!res.ok) {
        return;
    }
    m_deletedItems = res.data.toArray();
    for (const auto &item : m_deletedItems) {
        const QJsonObject obj = item.toObject();
        m_deletedList->addItem(
            obj.value("path").toString() + "  (deleted " +
            obj.value("deleted_at_utc").toString().left(10) + ")");
    }
}

void HistoryDialog::restoreSelectedDeleted() {
    const int row = m_deletedList->currentRow();
    if (row < 0 || row >= m_deletedItems.size()) {
        return;
    }
    const QJsonObject obj = m_deletedItems.at(row).toObject();
    QJsonObject params;
    params["folder_id"] = m_folderId;
    params["commit_id"] = obj.value("commit_id").toString();
    params["rel_path"] = obj.value("path").toString();

    const IpcResult res = DaemonIpcClient::call("restore_file", params);
    if (!res.ok) {
        QMessageBox::warning(this, "Restore Failed", res.errorMessage);
        return;
    }
    QMessageBox::information(this, "File Restored", "Brought back: " + obj.value("path").toString());
}
