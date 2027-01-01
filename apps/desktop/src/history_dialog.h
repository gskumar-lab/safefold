#pragma once

#include <QDialog>
#include <QJsonArray>
#include <QListWidget>
#include <QTabWidget>

class HistoryDialog : public QDialog {
    Q_OBJECT
public:
    HistoryDialog(const QString &folderId, const QString &folderName, QWidget *parent = nullptr);

private slots:
    void restoreSelectedDeleted();

private:
    void loadHistory();
    void loadDeleted();

    QString m_folderId;
    QListWidget *m_historyList = nullptr;
    QListWidget *m_deletedList = nullptr;
    QJsonArray m_deletedItems;
};
