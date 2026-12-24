cmake_minimum_required(VERSION 3.20)
project(DeXLockProvider LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

add_library(DeXLockProvider SHARED
    dllmain.cpp
    DeXLockProvider.cpp
    IpcClient.cpp
    DeXLockProvider.def
)

target_link_libraries(DeXLockProvider PRIVATE
    credui
    secur32
    shlwapi
    crypt32
)

target_compile_definitions(DeXLockProvider PRIVATE
    UNICODE _UNICODE WIN32_LEAN_AND_MEAN
)
