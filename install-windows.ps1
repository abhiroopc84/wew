# Builds wew and installs it to %LOCALAPPDATA%\Programs\wew with a Desktop shortcut.
# The shortcut is assigned Ctrl+Alt+S as its Windows hotkey (change it in the shortcut Properties).
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\wew"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$Exe = Join-Path $InstallDir "wew.exe"
Copy-Item "target\release\wew.exe" $Exe -Force

$Shell = New-Object -ComObject WScript.Shell
$Desktop = [Environment]::GetFolderPath("Desktop")
$ShortcutPath = Join-Path $Desktop "wew.lnk"
$Shortcut = $Shell.CreateShortcut($ShortcutPath)
$Shortcut.TargetPath = $Exe
$Shortcut.WorkingDirectory = $InstallDir
$Shortcut.Description = "wew screenshot and annotation"
$Shortcut.Hotkey = "CTRL+ALT+S"
$Shortcut.Save()

Write-Host "Installed wew to $Exe"
Write-Host "Desktop shortcut created with hotkey Ctrl+Alt+S (Windows Explorer handles the shortcut key)."
Write-Host "Settings: run '$Exe --settings' or use the SETTINGS button in the editor."
