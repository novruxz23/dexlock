#pragma once
#include <windows.h>
#include <functional>
#include <string>
#include <thread>
#include <atomic>

/// Non-blocking Named Pipe client connecting `DeXLockProvider.dll` (inside LogonUI.exe)
/// or `LockScreenUI.exe` to the boot-time `dexlock-win` Rust daemon.
class IpcClient {
public:
    using EventCallback = std::function<void(const std::string& jsonLine)>;

    explicit IpcClient(std::wstring pipeName = L"\\\\.\\pipe\\dexlock_ipc");
    ~IpcClient();

    void Start(EventCallback callback);
    void Stop();
    bool SendFallbackPassphrase(const std::string& passphrase);

private:
    void ListenLoop(EventCallback callback);

    std::wstring m_pipeName;
    HANDLE m_pipe = INVALID_HANDLE_VALUE;
    std::atomic<bool> m_running{false};
    std::thread m_thread;
};
