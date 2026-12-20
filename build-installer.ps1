# Builds the release wew.exe, then embeds it (compressed) into the lean Windows-only
# blueprint installer. Output: dist\wew-setup.exe
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $Root
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "wew release build failed" }
# The installer uses a lean Windows-only Rune feature set, so it keeps its own target dir
# to avoid rebuilding Rune back and forth with the full-featured app.
cargo build --release --manifest-path installer\Cargo.toml --target-dir target-lean
if ($LASTEXITCODE -ne 0) { throw "installer build failed" }
New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item target-lean\release\wew-setup.exe dist\wew-setup.exe -Force
Write-Host "Installer written to $(Join-Path $Root 'dist\wew-setup.exe')"
