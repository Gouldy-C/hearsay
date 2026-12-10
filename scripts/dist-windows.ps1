# Build the Windows download: dist\hearsay-<version>-windows-x64.zip
#
# Requires Rust and the Visual Studio C++ Build Tools. Run from anywhere:
#   powershell -ExecutionPolicy Bypass -File scripts\dist-windows.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
$name = "hearsay-$version-windows-x64"
$stage = Join-Path $root "dist\$name"

Write-Host "Building Hearsay $version for Windows..."
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
cargo test --release --locked
if ($LASTEXITCODE -ne 0) { throw "tests failed" }

if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item target\release\hearsay.exe, target\release\hearsayw.exe, README.md, LICENSE $stage

# Double-click installers/launchers.
Set-Content -Encoding ascii -Path (Join-Path $stage 'Install Hearsay.cmd') -Value @'
@echo off
rem Installs Hearsay for this user: Start Menu entry, start at login, voice download (~350 MB, once).
"%~dp0hearsay.exe" install
echo.
pause
'@
Set-Content -Encoding ascii -Path (Join-Path $stage 'Uninstall Hearsay.cmd') -Value @'
@echo off
"%LOCALAPPDATA%\Programs\Hearsay\hearsay.exe" uninstall
echo.
pause
'@

$zip = Join-Path $root "dist\$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\*" -DestinationPath $zip
$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
"$hash  $name.zip" | Set-Content -Encoding ascii "$zip.sha256"
Write-Host "Built $zip"
Write-Host "sha256 $hash"
