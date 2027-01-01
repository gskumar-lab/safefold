cmake_minimum_required(VERSION 3.20)
project(safefold-desktop LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 REQUIRED COMPONENTS Widgets Network)

add_executable(safefold-desktop
    src/main.cpp
    src/ipc_client.h
    src/ipc_client.cpp
    src/onboarding_dialog.h
    src/onboarding_dialog.cpp
    src/conflict_dialog.h
    src/conflict_dialog.cpp
    src/history_dialog.h
    src/history_dialog.cpp
    src/main_window.h
    src/main_window.cpp
)

target_link_libraries(safefold-desktop PRIVATE Qt6::Widgets Qt6::Network)
