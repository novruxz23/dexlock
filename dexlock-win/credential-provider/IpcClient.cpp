#include "IpcClient.h"
#include <chrono>

IpcClient::IpcClient(std::wstring pipeName)
    : m_pipeName(std::move(pipeName)) {}

IpcClient::~IpcClient() {
    Stop();
}

void IpcClient::Start(EventCallback callback) {
    if (m_running.exchange(true)) return;
    m_thread = std::thread(&IpcClient::ListenLoop, this, std::move(callback));
}

void IpcClient::Stop() {
    if (!m_running.exchange(false)) return;
    if (m_pipe != INVALID_HANDLE_VALUE) {
        CancelIoEx(m_pipe, nullptr);
        CloseHandle(m_pipe);
        m_pipe = INVALID_HANDLE_VALUE;
    }
    if (m_thread.joinable()) {
        m_thread.join();
    }
}

bool IpcClient::SendFallbackPassphrase(const std::string& passphrase) {
    if (m_pipe == INVALID_HANDLE_VALUE) return false;
    // Escape minimal JSON characters in passphrase before writing newline-delimited JSON
    std::string escaped;
    escaped.reserve(passphrase.size());
    for (char c : passphrase) {
        if (c == '\\' || c == '"') escaped.push_back('\\');
        escaped.push_back(c);
    }
    std::string payload = "{\"type\":\"fallback_unlock\",\"passphrase\":\"" + escaped + "\"}\n";
    DWORD written = 0;
    return WriteFile(m_pipe, payload.data(), static_cast<DWORD>(payload.size()), &written, nullptr) != 0;
}

void IpcClient::ListenLoop(EventCallback callback) {
    char buffer[2048];
    std::string partial;

    while (m_running.load()) {
        HANDLE hPipe = CreateFileW(
            m_pipeName.c_str(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            nullptr,
            OPEN_EXISTING,
            0,
            nullptr
        );

        if (hPipe == INVALID_HANDLE_VALUE) {
            std::this_thread::sleep_for(std::chrono::milliseconds(500));
            continue;
        }
        m_pipe = hPipe;

        while (m_running.load()) {
            DWORD bytesRead = 0;
            BOOL ok = ReadFile(hPipe, buffer, sizeof(buffer) - 1, &bytesRead, nullptr);
            if (!ok || bytesRead == 0) {
                break;
            }
            buffer[bytesRead] = '\0';
            partial.append(buffer, bytesRead);

            size_t pos = 0;
            while ((pos = partial.find('\n')) != std::string::npos) {
                std::string line = partial.substr(0, pos);
                partial.erase(0, pos + 1);
                if (!line.empty() && callback) {
                    callback(line);
                }
            }
        }

        if (m_pipe == hPipe) {
            CloseHandle(m_pipe);
            m_pipe = INVALID_HANDLE_VALUE;
        }
        partial.clear();
        std::this_thread::sleep_for(std::chrono::milliseconds(300));
    }
}
