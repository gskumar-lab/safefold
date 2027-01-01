#include "onboarding_dialog.h"
#include "ipc_client.h"

#include <QDir>
#include <QFileDialog>
#include <QFormLayout>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QLabel>
#include <QMessageBox>
#include <QPushButton>
#include <QVBoxLayout>

OnboardingDialog::OnboardingDialog(QWidget *parent) : QDialog(parent) {
    setWindowTitle("Add a Synced Folder");
    setMinimumWidth(520);

    auto *root = new QVBoxLayout(this);

    auto *intro = new QLabel(
        "<b>Pick any folder on your computer.</b><br>"
        "SafeFold will save snapshots automatically and keep it in sync across your devices.");
    intro->setWordWrap(true);
    root->addWidget(intro);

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

    root->addLayout(form);

    auto *recipeBox = new QGroupBox("What kind of files are in this folder?");
    auto *recipeLayout = new QVBoxLayout(recipeBox);
    m_notesRadio = new QRadioButton("Notes & Knowledge (Markdown, Obsidian, Logseq — ignores editor cache)");
    m_financeRadio = new QRadioButton("Finance & Ledgers (Journals, spreadsheets — extra deletion protection)");
    m_booksRadio = new QRadioButton("Books & eBooks (PDFs, EPUBs, cheatsheets — automatic large-file storage)");
    m_generalRadio = new QRadioButton("General Folder (Personal files & documents)");
    m_notesRadio->setChecked(true);

    recipeLayout->addWidget(m_notesRadio);
    recipeLayout->addWidget(m_financeRadio);
    recipeLayout->addWidget(m_booksRadio);
    recipeLayout->addWidget(m_generalRadio);
    root->addWidget(recipeBox);

    auto *buttons = new QHBoxLayout();
    buttons->addStretch();
    auto *cancelBtn = new QPushButton("Cancel");
    auto *addBtn = new QPushButton("Start Syncing");
    addBtn->setDefault(true);
    connect(cancelBtn, &QPushButton::clicked, this, &QDialog::reject);
    connect(addBtn, &QPushButton::clicked, this, &OnboardingDialog::submitFolder);
    buttons->addWidget(cancelBtn);
    buttons->addWidget(addBtn);
    root->addLayout(buttons);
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
