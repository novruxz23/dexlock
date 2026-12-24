cmake_minimum_required(VERSION 3.20)
project(DeXLockUI LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

add_executable(DeXLockUI WIN32
    LockScreenUI.cpp
    ../credential-provider/IpcClient.cpp
)

target_include_directories(DeXLockUI PRIVATE ../credential-provider)

target_link_libraries(DeXLockUI PRIVATE
    d2d1
    dwrite
    user32
    gdi32
)

target_compile_definitions(DeXLockUI PRIVATE UNICODE _UNICODE WIN32_LEAN_AND_MEAN)
