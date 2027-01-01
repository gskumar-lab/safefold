#include "conflict_dialog.h"
#include "ipc_client.h"

#include <QHBoxLayout>
#include <QJsonObject>
#include <QMessageBox>
#include <QPushButton>
#include <QSplitter>
#include <QVBoxLayout>

ConflictDialog::ConflictDialog(QWidget *parent) : QDialog(parent) {
    setWindowTitle("Review Simultaneous Edits");
    resize(820, 520);

    auto *root = new QVBoxLayout(this);
    m_summaryLabel = new QLabel(
        "When two devices edit the same file before syncing, SafeFold safely keeps both copies.");
    m_summaryLabel->setWordWrap(true);
    root->addWidget(m_summaryLabel);

    auto *splitter = new QSplitter(Qt::Horizontal);
    m_list = new QListWidget();
    m_list->setMaximumWidth(250);
    connect(m_list, &QListWidget::currentRowChanged, this, &ConflictDialog::onSelectionChanged);

    auto *compareWidget = new QWidget();
    auto *compareLayout = new QVBoxLayout(compareWidget);
    auto *headers = new QHBoxLayout();
    headers->addWidget(new QLabel("<b>This Device's Version</b>"));
    headers->addWidget(new QLabel("<b>Other Device's Version</b>"));
    compareLayout->addLayout(headers);

    auto *panes = new QHBoxLayout();
    m_localView = new QTextEdit();
    m_localView->setReadOnly(true);
    m_remoteView = new QTextEdit();
    m_remoteView->setReadOnly(true);
    panes->addWidget(m_localView);
    panes->addWidget(m_remoteView);
    compareLayout->addLayout(panes, 1);

    auto *actions = new QHBoxLayout();
    auto *mineBtn = new QPushButton("Keep This Device's");
    auto *theirsBtn = new QPushButton("Keep Other Device's");
    auto *bothBtn = new QPushButton("Keep Both Files");
    connect(mineBtn, &QPushButton::clicked, this, &ConflictDialog::resolveKeepMine);
    connect(theirsBtn, &QPushButton::clicked, this, &ConflictDialog::resolveKeepTheirs);
    connect(bothBtn, &QPushButton::clicked, this, &ConflictDialog::resolveKeepBoth);
    actions->addWidget(mineBtn);
    actions->addWidget(theirsBtn);
    actions->addWidget(bothBtn);
    actions->addStretch();
    auto *closeBtn = new QPushButton("Close");
    connect(closeBtn, &QPushButton::clicked, this, &QDialog::accept);
    actions->addWidget(closeBtn);
    compareLayout->addLayout(actions);

    splitter->addWidget(m_list);
    splitter->addWidget(compareWidget);
    root->addWidget(splitter, 1);

    loadConflicts();
}

void ConflictDialog::loadConflicts() {
    m_list->clear();
    m_localView->clear();
    m_remoteView->clear();

    const IpcResult res = DaemonIpcClient::call("list_conflicts");
    if (!res.ok) {
        QMessageBox::warning(this, "Error", res.errorMessage);
        return;
    }

    m_conflicts = res.data.toArray();
    for (const auto &item : m_conflicts) {
        const QJsonObject obj = item.toObject();
        m_list->addItem(obj.value("original_path").toString() + " (from " +
                        obj.value("source_device").toString() + ")");
    }
    if (!m_conflicts.isEmpty()) {
        m_list->setCurrentRow(0);
    } else {
        m_summaryLabel->setText("All simultaneous edits have been resolved!");
    }
}

void ConflictDialog::onSelectionChanged(int row) {
    if (row < 0 || row >= m_conflicts.size()) {
        return;
    }
    const QJsonObject obj = m_conflicts.at(row).toObject();
    QJsonObject params;
    params["folder_id"] = obj.value("folder_id").toString();
    params["original_path"] = obj.value("original_path").toString();
    params["conflict_copy_path"] = obj.value("conflict_copy_path").toString();

    const IpcResult res = DaemonIpcClient::call("get_conflict_preview", params);
    if (!res.ok) {
        return;
    }
    const QJsonObject preview = res.data.toObject();
    m_localView->setPlainText(preview.value("local_preview").toString());
    m_remoteView->setPlainText(preview.value("remote_preview").toString());
}

void ConflictDialog::resolveKeepMine() { submitChoice("keep_mine"); }
void ConflictDialog::resolveKeepTheirs() { submitChoice("keep_theirs"); }
void ConflictDialog::resolveKeepBoth() { submitChoice("keep_both"); }

void ConflictDialog::submitChoice(const QString &choice) {
    const int row = m_list->currentRow();
    if (row < 0 || row >= m_conflicts.size()) {
        return;
    }
    const QJsonObject obj = m_conflicts.at(row).toObject();
    QJsonObject params;
    params["conflict_id"] = obj.value("id");
    params["folder_id"] = obj.value("folder_id");
    params["original_path"] = obj.value("original_path");
    params["conflict_copy_path"] = obj.value("conflict_copy_path");
    params["choice"] = choice;

    const IpcResult res = DaemonIpcClient::call("resolve_conflict", params);
    if (!res.ok) {
        QMessageBox::warning(this, "Could Not Resolve", res.errorMessage);
        return;
    }
    loadConflicts();
}
