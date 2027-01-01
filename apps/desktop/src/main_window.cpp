#include "main_window.h"
#include "conflict_dialog.h"
#include "history_dialog.h"
#include "ipc_client.h"
#include "onboarding_dialog.h"

#include <QDesktopServices>
#include <QFrame>
#include <QHBoxLayout>
#include <QJsonArray>
#include <QJsonObject>
#include <QMessageBox>
#include <QScrollArea>
#include <QUrl>

MainWindow::MainWindow(QWidget *parent) : QMainWindow(parent) {
    setWindowTitle("SafeFold — Simple Folder Backup & Sync");
    resize(760, 520);

    auto *central = new QWidget(this);
    auto *root = new QVBoxLayout(central);

    auto *header = new QHBoxLayout();
    auto *title = new QLabel("<h2 style='margin:0'>SafeFold</h2><span style='color:gray'>Your folders stay plain on disk and backed up automatically</span>");
    header->addWidget(title, 1);

    m_conflictsBtn = new QPushButton("Review Simultaneous Edits");
    m_conflictsBtn->setVisible(false);
    connect(m_conflictsBtn, &QPushButton::clicked, this, &MainWindow::openConflictResolver);
    header->addWidget(m_conflictsBtn);

    auto *syncAllBtn = new QPushButton("Sync All Now");
    connect(syncAllBtn, &QPushButton::clicked, this, &MainWindow::syncAllNow);
    header->addWidget(syncAllBtn);

    auto *addBtn = new QPushButton("+ Add Folder");
    addBtn->setDefault(true);
    connect(addBtn, &QPushButton::clicked, this, &MainWindow::openAddFolderWizard);
    header->addWidget(addBtn);

    root->addLayout(header);

    m_bannerLabel = new QLabel();
    m_bannerLabel->setWordWrap(true);
    root->addWidget(m_bannerLabel);

    auto *scroll = new QScrollArea();
    scroll->setWidgetResizable(true);
    auto *scrollContent = new QWidget();
    m_cardsLayout = new QVBoxLayout(scrollContent);
    m_cardsLayout->setAlignment(Qt::AlignTop);
    scroll->setWidget(scrollContent);
    root->addWidget(scroll, 1);

    auto *footer = new QHBoxLayout();
    auto *hint = new QLabel("<span style='color:gray'>Closing this window keeps background syncing running.</span>");
    auto *stopQuitBtn = new QPushButton("Stop Sync & Quit");
    auto *closeWinBtn = new QPushButton("Close Window");
    connect(stopQuitBtn, &QPushButton::clicked, this, &MainWindow::stopSyncAndQuit);
    connect(closeWinBtn, &QPushButton::clicked, this, &QWidget::close);
    footer->addWidget(hint, 1);
    footer->addWidget(stopQuitBtn);
    footer->addWidget(closeWinBtn);
    root->addLayout(footer);

    setCentralWidget(central);

    m_pollTimer = new QTimer(this);
    m_pollTimer->setInterval(3000);
    connect(m_pollTimer, &QTimer::timeout, this, &MainWindow::refreshStatus);
    m_pollTimer->start();

    refreshStatus();
}

void MainWindow::clearFolderCards() {
    while (QLayoutItem *item = m_cardsLayout->takeAt(0)) {
        if (QWidget *w = item->widget()) {
            w->deleteLater();
        }
        delete item;
    }
}

void MainWindow::refreshStatus() {
    const IpcResult res = DaemonIpcClient::call("list_status");
    clearFolderCards();

    if (!res.ok) {
        m_bannerLabel->setText("<b>Background service offline:</b> " + res.errorMessage);
        m_conflictsBtn->setVisible(false);
        return;
    }

    const QJsonArray folders = res.data.toArray();
    if (folders.isEmpty()) {
        m_bannerLabel->setText("No folders synced yet. Click <b>+ Add Folder</b> to get started in under a minute.");
        m_conflictsBtn->setVisible(false);
        return;
    }

    int totalConflicts = 0;
    for (const auto &v : folders) {
        totalConflicts += v.toObject().value("unresolved_conflicts").toInt(0);
    }

    if (totalConflicts > 0) {
        m_conflictsBtn->setText(QString("Review Edits (%1)").arg(totalConflicts));
        m_conflictsBtn->setVisible(true);
    } else {
        m_conflictsBtn->setVisible(false);
    }

    m_bannerLabel->setText(QString("<b>Ready:</b> %1 synced folder(s) active in background.").arg(folders.size()));

    for (const auto &val : folders) {
        const QJsonObject f = val.toObject();
        const QString folderId = f.value("folder_id").toString();
        const QString name = f.value("name").toString();
        const QString localPath = f.value("local_path").toString();
        const QString health = f.value("health").toString();
        const bool paused = f.value("paused").toBool();
        const QString lastError = f.value("last_error").toString();

        auto *card = new QFrame();
        card->setFrameShape(QFrame::StyledPanel);
        auto *cardLayout = new QHBoxLayout(card);

        QString statusLine = "All synced";
        if (paused) {
            statusLine = "Paused";
        } else if (health == "needs_attention") {
            statusLine = "Needs attention: " + lastError;
        } else if (health == "syncing") {
            statusLine = "Syncing...";
        }

        auto *info = new QLabel(QString("<b>%1</b><br><span style='color:gray'>%2</span><br>%3")
                                   .arg(name.toHtmlEscaped(), localPath.toHtmlEscaped(), statusLine.toHtmlEscaped()));
        info->setWordWrap(true);
        cardLayout->addWidget(info, 1);

        auto *openBtn = new QPushButton("Open");
        connect(openBtn, &QPushButton::clicked, this, [localPath]() {
            QDesktopServices::openUrl(QUrl::fromLocalFile(localPath));
        });

        auto *historyBtn = new QPushButton("Past Versions");
        connect(historyBtn, &QPushButton::clicked, this, [this, folderId, name]() {
            HistoryDialog dlg(folderId, name, this);
            dlg.exec();
        });

        auto *pauseBtn = new QPushButton(paused ? "Resume" : "Pause");
        connect(pauseBtn, &QPushButton::clicked, this, [this, folderId, paused]() {
            QJsonObject params;
            params["folder_id"] = folderId;
            params["paused"] = !paused;
            DaemonIpcClient::call("pause_folder", params);
            refreshStatus();
        });

        auto *removeBtn = new QPushButton("Stop Syncing");
        connect(removeBtn, &QPushButton::clicked, this, [this, folderId, name]() {
            const auto ans = QMessageBox::question(
                this,
                "Stop Syncing Folder?",
                QString("Stop syncing '%1'?\n\nYour files stay safe on your computer; only cloud syncing stops.").arg(name));
            if (ans == QMessageBox::Yes) {
                QJsonObject params;
                params["folder_id"] = folderId;
                DaemonIpcClient::call("remove_folder", params);
                refreshStatus();
            }
        });

        cardLayout->addWidget(openBtn);
        cardLayout->addWidget(historyBtn);
        cardLayout->addWidget(pauseBtn);
        cardLayout->addWidget(removeBtn);

        m_cardsLayout->addWidget(card);
    }
}

void MainWindow::openAddFolderWizard() {
    OnboardingDialog dlg(this);
    if (dlg.exec() == QDialog::Accepted) {
        refreshStatus();
    }
}

void MainWindow::syncAllNow() {
    const IpcResult res = DaemonIpcClient::call("sync_now", QJsonObject(), 20000);
    if (!res.ok) {
        QMessageBox::warning(this, "Sync Issue", res.errorMessage);
    }
    refreshStatus();
}

void MainWindow::openConflictResolver() {
    ConflictDialog dlg(this);
    dlg.exec();
    refreshStatus();
}

void MainWindow::stopSyncAndQuit() {
    const auto ans = QMessageBox::question(
        this,
        "Stop Background Sync?",
        "Stop SafeFold's background sync service and quit?\n\nYour files stay safe on disk, but automatic syncing will pause until you start SafeFold again.");
    if (ans == QMessageBox::Yes) {
        DaemonIpcClient::call("shutdown");
        close();
    }
}
