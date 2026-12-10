# Build the Windows downloads:
#   dist\hearsay-<version>-windows-x64-setup.exe   installer (per-user, no admin)
#   dist\hearsay-<version>-windows-x64.zip         portable: unzip and run hearsayw.exe
#
# Requires Rust, the Visual Studio C++ Build Tools, and Inno Setup 6
# (https://jrsoftware.org/isdl.php). Run from anywhere:
#   powershell -ExecutionPolicy Bypass -File scripts\dist-windows.ps1 [-SkipBuild]
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
$name = "hearsay-$version-windows-x64"
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist $name

if (-not $SkipBuild) {
    Write-Host "Building Hearsay $version for Windows..."
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    cargo test --release --locked
    if ($LASTEXITCODE -ne 0) { throw "tests failed" }
}

New-Item -ItemType Directory -Force $dist | Out-Null

# Portable zip.
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item target\release\hearsay.exe, target\release\hearsayw.exe, README.md $stage
Copy-Item LICENSE (Join-Path $stage 'LICENSE.txt')
$zip = Join-Path $dist "$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\*" -DestinationPath $zip

# Installer.
$iscc = @(
    $env:ISCC,
    "$env:USERPROFILE\tools\innosetup\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 not found: install it from https://jrsoftware.org/isdl.php or set ISCC" }
$isccArgs = @("/Q", "/DAppVersion=$version", "/DOutputDir=$dist", "packaging\windows\hearsay.iss")
& $iscc @isccArgs
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
$setup = Join-Path $dist "$name-setup.exe"

foreach ($f in $setup, $zip) {
    $hash = (Get-FileHash -Algorithm SHA256 $f).Hash.ToLower()
    "$hash  $(Split-Path -Leaf $f)" | Set-Content -Encoding ascii "$f.sha256"
    Write-Host "Built $f"
}
