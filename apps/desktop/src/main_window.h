#pragma once

#include <QLabel>
#include <QMainWindow>
#include <QPushButton>
#include <QTimer>
#include <QVBoxLayout>

class MainWindow : public QMainWindow {
    Q_OBJECT
public:
    explicit MainWindow(QWidget *parent = nullptr);

private slots:
    void refreshStatus();
    void openAddFolderWizard();
    void syncAllNow();
    void openConflictResolver();
    void stopSyncAndQuit();

private:
    void clearFolderCards();

    QLabel *m_bannerLabel = nullptr;
    QPushButton *m_conflictsBtn = nullptr;
    QVBoxLayout *m_cardsLayout = nullptr;
    QTimer *m_pollTimer = nullptr;
};
