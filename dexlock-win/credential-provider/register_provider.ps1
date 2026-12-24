# Registers DeXLockProvider.dll safely (Admin PowerShell required).
# Keeps the default Windows Password Credential Provider intact for fallback recovery.
$ErrorActionPreference = "Stop"
$Clsid = "{A7D4F120-9C3B-4E1A-8B55-2F8C1E90D101}"
$DllPath = "C:\Windows\System32\DeXLockProvider.dll"

if (-not (Test-Path $DllPath)) {
    Write-Error "DLL not found at $DllPath. Copy build\Release\DeXLockProvider.dll first."
}

New-Item -Path "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers\$Clsid" -Force | Out-Null
Set-ItemProperty -Path "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers\$Clsid" -Name "(Default)" -Value "DeXLockProvider"

New-Item -Path "HKCR:\CLSID\$Clsid" -Force | Out-Null
Set-ItemProperty -Path "HKCR:\CLSID\$Clsid" -Name "(Default)" -Value "DeXLockProvider"

New-Item -Path "HKCR:\CLSID\$Clsid\InprocServer32" -Force | Out-Null
Set-ItemProperty -Path "HKCR:\CLSID\$Clsid\InprocServer32" -Name "(Default)" -Value $DllPath
Set-ItemProperty -Path "HKCR:\CLSID\$Clsid\InprocServer32" -Name "ThreadingModel" -Value "Apartment"

Write-Host "DeXLockProvider registered. Lock PC (Win+L) to test. Safe Mode removes it via unregister_provider.ps1."
