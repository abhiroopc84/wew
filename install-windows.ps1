# Builds wew and installs it to %LOCALAPPDATA%\Programs\wew with Desktop + Start Menu shortcuts.
# Also registers the windowless Print Screen listener (wew.exe --daemon) to start at sign-in:
# PrtSc opens capture, PrtSc+1..4 open a specific mode, Win+PrtSc quick-saves a full screen.
# The listener shows a notification-area icon; clicking it opens wew Settings.
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\wew"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Get-Process wew -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
$Exe = Join-Path $InstallDir "wew.exe"
Copy-Item "target\release\wew.exe" $Exe -Force

$Shell = New-Object -ComObject WScript.Shell
$Desktop = [Environment]::GetFolderPath("Desktop")
foreach ($n in @("Wew.lnk","Wew.lnk","Wew.lnk")) { $p = Join-Path $Desktop $n; if (Test-Path $p) { Remove-Item $p -Force } }
$Shortcut = $Shell.CreateShortcut((Join-Path $Desktop "Wew.lnk"))
$Shortcut.TargetPath = $Exe
$Shortcut.WorkingDirectory = $InstallDir
$Shortcut.Description = "Wew Screenshot and Annotation"
$Shortcut.Hotkey = ""
$Shortcut.Save()

$Programs = [Environment]::GetFolderPath("Programs")
foreach ($n in @("Wew.lnk","Wew.lnk","Wew.lnk")) { $p = Join-Path $Programs $n; if (Test-Path $p) { Remove-Item $p -Force } }
$StartShortcut = $Shell.CreateShortcut((Join-Path $Programs "Wew.lnk"))
$StartShortcut.TargetPath = $Exe
$StartShortcut.WorkingDirectory = $InstallDir
$StartShortcut.Description = "Wew Screenshot and Annotation"
$StartShortcut.Save()

reg add "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v "wew" /t REG_SZ /d "\"$Exe\" --daemon" /f | Out-Null
Start-Sleep -Milliseconds 400
Start-Process -FilePath $Exe -ArgumentList "--daemon" -WindowStyle Hidden

Write-Host "Installed wew to $Exe"
Write-Host "Desktop shortcut and Start Menu entry (app list) created."
Write-Host "Print Screen shortcuts: PrtSc capture, PrtSc+1..4 capture modes, Win+PrtSc quick full-screen save + copy."
Write-Host "Tray icon: click the Wew icon in the hidden-icons popup to open Settings."
Write-Host "Settings: run '$Exe --settings' or use the SETTINGS button in the editor."

