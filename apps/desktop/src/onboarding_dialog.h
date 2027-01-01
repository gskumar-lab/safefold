#pragma once

#include <QDialog>
#include <QJsonArray>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QPushButton>
#include <QRadioButton>

class OnboardingDialog : public QDialog {
    Q_OBJECT
public:
    explicit OnboardingDialog(QWidget *parent = nullptr);

private slots:
    void browseFolder();
    void submitFolder();
    void startGitHubLogin();
    void refreshCloudFolders();
    void joinSelectedCloudFolders();

private:
    void loadAccountStatus();

    QLabel *m_accountLabel = nullptr;
    QLineEdit *m_clientIdEdit = nullptr;
    QPushButton *m_githubLoginBtn = nullptr;

    QLineEdit *m_nameEdit = nullptr;
    QLineEdit *m_pathEdit = nullptr;
    QLineEdit *m_remoteEdit = nullptr;
    QRadioButton *m_notesRadio = nullptr;
    QRadioButton *m_financeRadio = nullptr;
    QRadioButton *m_booksRadio = nullptr;
    QRadioButton *m_generalRadio = nullptr;

    QListWidget *m_cloudList = nullptr;
    QJsonArray m_cloudRepos;
};
