# DeXLock Build & Deployment Guide

Follow these steps to compile, configure, and safely deploy DeXLock on Windows and Android.

## 1. Prerequisites

- **Windows PC (Target: Intel i5-4200M, 4 GB RAM, HD 4600, Windows 10/11 x64):**
  - Rust toolchain (`rustup`, `msvc` target: `x86_64-pc-windows-msvc`)
  - Visual Studio Build Tools 2022 ("Desktop development with C++") + Windows 10/11 SDK
  - CMake 3.20+
  - Python 3.10+ (optional, for the Argon2id hash utility)
- **Android Device (Android 10+ / API 29+; API 33+ recommended for hardware Ed25519):**
  - Android Studio / JDK 17 + Gradle + `adb`

---

## 2. Generate the Salted Argon2id Emergency Hash

Never hardcode the emergency recovery passphrase (`novrxkalpada`) in source code or binaries. Generate a salted Argon2id PHC hash first:

```powershell
# Option A: Using the Python helper script (requires argon2-cffi)
pip install argon2-cffi
python tools/gen_fallback_hash.py --passphrase "novrxkalpada"

# Option B: Using the compiled Rust daemon binary (no Python deps)
.\target\release\dexlock-win.exe --gen-hash
```

Copy the resulting `$argon2id$v=19$m=65536,t=3,p=1$...` string into `C:\ProgramData\DeXLock\dexlock.toml` under `fallback_argon2id_hash`.

---

## 3. Build the Windows Daemon (`dexlock-win`)

```powershell
cd dexlock-win
cargo build --release
```

Expected binary: `dexlock-win\target\release\dexlock-win.exe` (typically ~3–6 MB, `< 15 MB` RAM idle, `< 1%` CPU).

### Initial Configuration & Pairing

```powershell
New-Item -ItemType Directory -Force -Path "C:\ProgramData\DeXLock"
Copy-Item config\dexlock.toml.example "C:\ProgramData\DeXLock\dexlock.toml"
notepad "C:\ProgramData\DeXLock\dexlock.toml"   # Paste fallback_argon2id_hash & pc_id

# Run one-time pairing (prints QR JSON payload & one-time PIN)
.\target\release\dexlock-win.exe --pair

# Store your Windows account password encrypted with DPAPI (Local Machine scope)
.\target\release\dexlock-win.exe --store-cred --domain "." --username "$env:USERNAME"
```

### Install & Start the Boot-Time Windows Service

```powershell
# Run as Administrator
Copy-Item target\release\dexlock-win.exe "C:\Program Files\DeXLock\dexlock-win.exe"
sc.exe create DeXLockService binPath= "\"C:\Program Files\DeXLock\dexlock-win.exe\" --service" start= auto DisplayName= "DeXLock Biometric Unlock Service"
sc.exe description DeXLockService "Zero-trust LAN/USB biometric unlock daemon for Windows."
sc.exe start DeXLockService
```

---

## 4. Build & Register the Windows Credential Provider DLL

```powershell
cd dexlock-win\credential-provider
cmake -B build -G "Visual Studio 17 2022" -A x64
cmake --build build --config Release
```

### Build the Minimalist Direct2D Lock Screen UI

```powershell
cd dexlock-win\lockscreen-ui
cmake -B build -G "Visual Studio 17 2022" -A x64
cmake --build build --config Release
```

### Safe Registration (Read Recovery Note First!)

> **CRITICAL SAFETY NOTE:** Always test the Credential Provider while keeping **Windows Safe Mode** accessible and **never** disable the built-in Windows Password Credential Provider until you have verified DeXLock across 2+ lock/unlock cycles and a full reboot.

```powershell
# Run as Administrator
Copy-Item build\Release\DeXLockProvider.dll "C:\Windows\System32\DeXLockProvider.dll"
.\register_provider.ps1
```

### Safe Mode / Emergency Recovery (If LogonUI Misbehaves)

1. Hold **Shift** and click **Restart** from the lock screen power menu (or interrupt boot 3 times to enter WinRE).
2. Navigate to **Troubleshoot → Advanced options → Startup Settings → Restart → Press `4` (Safe Mode)**.
3. In Safe Mode (Admin Command Prompt or PowerShell), run:
   ```powershell
   powershell -ExecutionPolicy Bypass -File "C:\Program Files\DeXLock\unregister_provider.ps1"
   # Or directly delete the registry keys:
   reg delete "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers\{A7D4F120-9C3B-4E1A-8B55-2F8C1E90D101}" /f
   reg delete "HKCR\CLSID\{A7D4F120-9C3B-4E1A-8B55-2F8C1E90D101}" /f
   ```
4. Reboot normally — the default Windows login screen is immediately restored.

---

## 5. Build & Install the Android App (`dexlock-android`)

```bash
cd dexlock-android
./gradlew assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

### First-Launch Setup on Android

1. Open **DeXLock** once and complete the guided permission onboarding:
   - Biometric authentication (`USE_BIOMETRIC`)
   - Display over other apps (`SYSTEM_ALERT_WINDOW`)
   - Ignore battery optimizations (`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`)
   - Notifications (`POST_NOTIFICATIONS`)
2. Pair with `DESKTOP-B4BUCAJ` using the QR code or manual LAN IP + PIN from `dexlock-win --pair`.
3. Once paired, you do not need to open the app again — `UnlockListenerService` starts automatically on boot and pops up the Bluetooth-style bottom sheet whenever Windows locks.
4. For **USB Tethering**, connect the phone via USB, enable USB Tethering, and ensure Windows Firewall allows inbound/outbound TCP `49721` and UDP `49722` on the Private/USB network profile:
   ```powershell
   New-NetFirewallRule -DisplayName "DeXLock TCP" -Direction Inbound -Protocol TCP -LocalPort 49721 -Action Allow -Profile Private
   New-NetFirewallRule -DisplayName "DeXLock UDP" -Direction Inbound -Protocol UDP -LocalPort 49722 -Action Allow -Profile Private
   ```

---

## 6. Automated Builds with GitHub Actions

Pre-configured workflows are included under `.github/workflows/`:

| Workflow | Trigger | Output Artifact |
| --- | --- | --- |
| `build-windows.yml` | Push/PR touching `dexlock-win/**` (or manual dispatch) | `dexlock-win-x64` (`dexlock-win.exe`, `DeXLockProvider.dll`, `DeXLockUI.exe`, PS1 scripts, example config) |
| `build-android.yml` | Push/PR touching `dexlock-android/**` (or manual dispatch) | `dexlock-android-debug-apk` (`app-debug.apk`) |
| `release.yml` | Git tag matching `v*` (e.g. `git tag v1.0.0 && git push --tags`) | Published GitHub Release with `dexlock-win-x64.zip`, `app-debug.apk`, `PROTOCOL.md`, `BUILD_AND_DEPLOY.md`, and `tools/gen_fallback_hash.py` |

To enable automatic builds after pushing the repository to GitHub:

```bash
git init
git add .
git commit -m "Initial DeXLock commit with GitHub Actions CI/CD"
git branch -M main
git remote add origin https://github.com/<USERNAME>/dexlock.git
git push -u origin main

# Optional: trigger a full GitHub Release
git tag v1.0.0
git push origin v1.0.0
```
