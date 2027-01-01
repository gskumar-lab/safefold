#pragma once

#include <QDialog>
#include <QJsonArray>
#include <QLabel>
#include <QListWidget>
#include <QTextEdit>

class ConflictDialog : public QDialog {
    Q_OBJECT
public:
    explicit ConflictDialog(QWidget *parent = nullptr);

private slots:
    void onSelectionChanged(int row);
    void resolveKeepMine();
    void resolveKeepTheirs();
    void resolveKeepBoth();

private:
    void loadConflicts();
    void submitChoice(const QString &choice);

    QJsonArray m_conflicts;
    QListWidget *m_list = nullptr;
    QLabel *m_summaryLabel = nullptr;
    QTextEdit *m_localView = nullptr;
    QTextEdit *m_remoteView = nullptr;
};
