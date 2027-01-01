#include "onboarding_dialog.h"
#include "ipc_client.h"

#include <QApplication>
#include <QClipboard>
#include <QDesktopServices>
#include <QDir>
#include <QFileDialog>
#include <QFormLayout>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QJsonObject>
#include <QMessageBox>
#include <QProcessEnvironment>
#include <QTabWidget>
#include <QUrl>
#include <QVBoxLayout>

OnboardingDialog::OnboardingDialog(QWidget *parent) : QDialog(parent) {
    setWindowTitle("Add Synced Folders");
    setMinimumWidth(560);

    auto *root = new QVBoxLayout(this);

    auto *accountBox = new QGroupBox("Cloud Account (Optional for Local Backups)");
    auto *accLayout = new QVBoxLayout(accountBox);
    auto *accRow = new QHBoxLayout();
    m_accountLabel = new QLabel("Checking account...");
    m_githubLoginBtn = new QPushButton("Continue with GitHub");
    connect(m_githubLoginBtn, &QPushButton::clicked, this, &OnboardingDialog::startGitHubLogin);
    accRow->addWidget(m_accountLabel, 1);
    accRow->addWidget(m_githubLoginBtn);
    accLayout->addLayout(accRow);

    m_clientIdEdit = new QLineEdit();
    m_clientIdEdit->setPlaceholderText("GitHub App Client ID (or set SAFEFOLD_GITHUB_CLIENT_ID)");
    const QString envCid =
        QProcessEnvironment::systemEnvironment().value("SAFEFOLD_GITHUB_CLIENT_ID");
    if (!envCid.isEmpty()) {
        m_clientIdEdit->setText(envCid);
    }
    accLayout->addWidget(m_clientIdEdit);
    root->addWidget(accountBox);

    auto *tabs = new QTabWidget();

    // Tab 1: Sync a folder on this computer
    auto *localTab = new QWidget();
    auto *localLayout = new QVBoxLayout(localTab);

    auto *form = new QFormLayout();
    m_pathEdit = new QLineEdit();
    m_pathEdit->setPlaceholderText(QDir::homePath() + "/Documents/Notes");
    auto *browseBtn = new QPushButton("Choose Folder...");
    connect(browseBtn, &QPushButton::clicked, this, &OnboardingDialog::browseFolder);
    auto *pathRow = new QHBoxLayout();
    pathRow->addWidget(m_pathEdit, 1);
    pathRow->addWidget(browseBtn);
    form->addRow("Folder Location:", pathRow);

    m_nameEdit = new QLineEdit();
    m_nameEdit->setPlaceholderText("e.g., Personal Notes");
    form->addRow("Friendly Name:", m_nameEdit);

    m_remoteEdit = new QLineEdit();
    m_remoteEdit->setPlaceholderText("Optional cloud link (leave blank for local backups first)");
    form->addRow("Cloud Backup Link:", m_remoteEdit);
    localLayout->addLayout(form);

    auto *recipeBox = new QGroupBox("What kind of files are in this folder?");
    auto *recipeLayout = new QVBoxLayout(recipeBox);
    m_notesRadio = new QRadioButton("Notes && Knowledge (Markdown, Obsidian, Logseq)");
    m_financeRadio = new QRadioButton("Finance && Ledgers (Journals, expense trackers)");
    m_booksRadio = new QRadioButton("Books && eBooks (PDFs, EPUBs, cheatsheets)");
    m_generalRadio = new QRadioButton("General Folder (Personal documents)");
    m_notesRadio->setChecked(true);
    recipeLayout->addWidget(m_notesRadio);
    recipeLayout->addWidget(m_financeRadio);
    recipeLayout->addWidget(m_booksRadio);
    recipeLayout->addWidget(m_generalRadio);
    localLayout->addWidget(recipeBox);

    auto *localActions = new QHBoxLayout();
    localActions->addStretch();
    auto *cancelBtn = new QPushButton("Cancel");
    auto *addBtn = new QPushButton("Start Syncing");
    addBtn->setDefault(true);
    connect(cancelBtn, &QPushButton::clicked, this, &QDialog::reject);
    connect(addBtn, &QPushButton::clicked, this, &OnboardingDialog::submitFolder);
    localActions->addWidget(cancelBtn);
    localActions->addWidget(addBtn);
    localLayout->addLayout(localActions);
    tabs->addTab(localTab, "Sync a Folder on This PC");

    // Tab 2: 2nd-Device Checklist
    auto *cloudTab = new QWidget();
    auto *cloudLayout = new QVBoxLayout(cloudTab);
    cloudLayout->addWidget(new QLabel(
        "Check any folders from your other devices to download into ~/Documents/:"));
    m_cloudList = new QListWidget();
    cloudLayout->addWidget(m_cloudList, 1);

    auto *cloudActions = new QHBoxLayout();
    auto *refreshBtn = new QPushButton("Refresh Cloud Folders");
    auto *joinBtn = new QPushButton("Start Syncing Selected");
    connect(refreshBtn, &QPushButton::clicked, this, &OnboardingDialog::refreshCloudFolders);
    connect(joinBtn, &QPushButton::clicked, this, &OnboardingDialog::joinSelectedCloudFolders);
    cloudActions->addWidget(refreshBtn);
    cloudActions->addStretch();
    cloudActions->addWidget(joinBtn);
    cloudLayout->addLayout(cloudActions);
    tabs->addTab(cloudTab, "Download From Another Device");

    root->addWidget(tabs, 1);
    loadAccountStatus();
}

void OnboardingDialog::loadAccountStatus() {
    const IpcResult res = DaemonIpcClient::call("get_account_status");
    if (!res.ok) {
        m_accountLabel->setText("Background service offline");
        return;
    }
    const QJsonObject obj = res.data.toObject();
    if (obj.value("signed_in").toBool()) {
        m_accountLabel->setText("Signed in as <b>" + obj.value("username").toString() + "</b>");
        m_githubLoginBtn->setText("Reconnect");
        m_clientIdEdit->setVisible(false);
    } else {
        m_accountLabel->setText("Not signed in yet");
    }
}

void OnboardingDialog::startGitHubLogin() {
    const QString clientId = m_clientIdEdit->text().trimmed();
    if (clientId.isEmpty()) {
        QMessageBox::information(
            this,
            "GitHub Client ID Needed",
            "Enter your GitHub App / OAuth Device Flow Client ID (or set SAFEFOLD_GITHUB_CLIENT_ID).");
        return;
    }

    QJsonObject startParams;
    startParams["client_id"] = clientId;
    const IpcResult startRes = DaemonIpcClient::call("start_github_login", startParams, 15000);
    if (!startRes.ok) {
        QMessageBox::warning(this, "GitHub Sign-In Failed", startRes.errorMessage);
        return;
    }

    const QJsonObject prompt = startRes.data.toObject();
    const QString code = prompt.value("user_code").toString();
    const QString uri = prompt.value("verification_uri").toString();
    QApplication::clipboard()->setText(code);
    QDesktopServices::openUrl(QUrl(uri));

    QMessageBox::information(
        this,
        "Finish Sign-In in Browser",
        QString("Your code <b>%1</b> has been copied to the clipboard.<br><br>"
                "Paste it at <b>%2</b>, approve access, then click OK.")
            .arg(code.toHtmlEscaped(), uri.toHtmlEscaped()));

    QJsonObject completeParams;
    completeParams["client_id"] = clientId;
    completeParams["prompt"] = prompt;
    const IpcResult doneRes = DaemonIpcClient::call("complete_github_login", completeParams, 60000);
    if (!doneRes.ok) {
        QMessageBox::warning(this, "GitHub Sign-In Incomplete", doneRes.errorMessage);
        return;
    }
    loadAccountStatus();
    refreshCloudFolders();
}

void OnboardingDialog::refreshCloudFolders() {
    m_cloudList->clear();
    const IpcResult res = DaemonIpcClient::call("discover_cloud_folders", QJsonObject(), 15000);
    if (!res.ok) {
        QMessageBox::warning(this, "Could Not List Cloud Folders", res.errorMessage);
        return;
    }
    m_cloudRepos = res.data.toArray();
    for (const auto &v : m_cloudRepos) {
        const QJsonObject r = v.toObject();
        auto *item = new QListWidgetItem(
            r.value("display_name").toString() + "  (" +
            QString::number(r.value("size_kb").toInt()) + " KB)");
        item->setFlags(item->flags() | Qt::ItemIsUserCheckable);
        item->setCheckState(Qt::Checked);
        m_cloudList->addItem(item);
    }
}

void OnboardingDialog::joinSelectedCloudFolders() {
    for (int i = 0; i < m_cloudList->count(); ++i) {
        auto *item = m_cloudList->item(i);
        if (item->checkState() != Qt::Checked) {
            continue;
        }
        const QJsonObject repo = m_cloudRepos.at(i).toObject();
        const QString name = repo.value("display_name").toString();
        QJsonObject params;
        params["name"] = name;
        params["local_path"] = QDir::homePath() + "/Documents/" + name;
        params["remote_url"] = repo.value("clone_url").toString();
        params["recipe"] = "general";
        params["space_saver_depth"] = QJsonValue(QJsonValue::Null);

        const IpcResult res = DaemonIpcClient::call("join_cloud_folder", params, 30000);
        if (!res.ok) {
            QMessageBox::warning(this, "Could Not Download " + name, res.errorMessage);
            return;
        }
    }
    accept();
}

void OnboardingDialog::browseFolder() {
    const QString picked = QFileDialog::getExistingDirectory(
        this,
        "Choose Folder to Sync",
        QDir::homePath());
    if (!picked.isEmpty()) {
        m_pathEdit->setText(picked);
        if (m_nameEdit->text().trimmed().isEmpty()) {
            m_nameEdit->setText(QDir(picked).dirName());
        }
    }
}

void OnboardingDialog::submitFolder() {
    const QString path = m_pathEdit->text().trimmed();
    if (path.isEmpty()) {
        QMessageBox::warning(this, "Folder Needed", "Please choose a folder to sync.");
        return;
    }

    QString name = m_nameEdit->text().trimmed();
    if (name.isEmpty()) {
        name = QDir(path).dirName();
    }

    QString recipe = "general";
    if (m_notesRadio->isChecked()) {
        recipe = "notes";
    } else if (m_financeRadio->isChecked()) {
        recipe = "finance_ledgers";
    } else if (m_booksRadio->isChecked()) {
        recipe = "books_ebooks";
    }

    QJsonObject params;
    params["name"] = name;
    params["local_path"] = path;
    params["recipe"] = recipe;
    const QString remote = m_remoteEdit->text().trimmed();
    params["remote_url"] = remote.isEmpty() ? QJsonValue(QJsonValue::Null) : QJsonValue(remote);

    const IpcResult res = DaemonIpcClient::call("add_folder", params, 15000);
    if (!res.ok) {
        QMessageBox::warning(this, "Could Not Add Folder", res.errorMessage);
        return;
    }
    accept();
}
