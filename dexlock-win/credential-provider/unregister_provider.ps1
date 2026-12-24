# Unregisters DeXLockProvider.dll and restores default Windows logon behavior.
$Clsid = "{A7D4F120-9C3B-4E1A-8B55-2F8C1E90D101}"
Remove-Item -Path "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers\$Clsid" -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item -Path "HKCR:\CLSID\$Clsid" -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "DeXLockProvider unregistered successfully."
