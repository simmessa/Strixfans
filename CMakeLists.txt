cmake_minimum_required(VERSION 3.19)
project(strix_fans LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 REQUIRED COMPONENTS Widgets)

add_executable(strix-fans
  src/main.cpp
  src/backend.cpp
  src/curvewidget.cpp
  src/mainwindow.cpp
  src/theme.cpp
  src/autostart.cpp
  src/profile.cpp
)
target_link_libraries(strix-fans PRIVATE Qt6::Widgets)

enable_testing()
add_executable(test-backend tests/test_backend.cpp src/backend.cpp)
target_link_libraries(test-backend PRIVATE Qt6::Core)
add_test(NAME backend COMMAND test-backend)