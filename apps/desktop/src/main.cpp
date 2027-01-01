#include "main_window.h"
#include <QApplication>

int main(int argc, char *argv[]) {
    QApplication app(argc, argv);
    app.setApplicationName("SafeFold");
    app.setOrganizationName("SafeFold");

    MainWindow win;
    win.show();
    return app.exec();
}
