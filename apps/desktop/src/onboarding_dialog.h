#pragma once

#include <QDialog>
#include <QLineEdit>
#include <QRadioButton>

class OnboardingDialog : public QDialog {
    Q_OBJECT
public:
    explicit OnboardingDialog(QWidget *parent = nullptr);

private slots:
    void browseFolder();
    void submitFolder();

private:
    QLineEdit *m_nameEdit = nullptr;
    QLineEdit *m_pathEdit = nullptr;
    QLineEdit *m_remoteEdit = nullptr;
    QRadioButton *m_notesRadio = nullptr;
    QRadioButton *m_financeRadio = nullptr;
    QRadioButton *m_booksRadio = nullptr;
    QRadioButton *m_generalRadio = nullptr;
};
