# Build the Windows downloads:
#   dist\hearsay-<version>-windows-x64-setup.exe   installer (per-user, no admin)
#   dist\hearsay-<version>-windows-x64.zip         portable: unzip and run hearsayw.exe
#
# Requires Rust, the Visual Studio C++ Build Tools, and Inno Setup 6
# (https://jrsoftware.org/isdl.php). Run from anywhere:
#   powershell -ExecutionPolicy Bypass -File scripts\dist-windows.ps1 [-SkipBuild]
#
# Code signing (optional): set HEARSAY_SIGN_COMMAND to a signing command line in
# which $f stands for the file to sign, e.g. for Azure Artifact Signing:
#   signtool.exe sign /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256
#     /dlib C:\path\Azure.CodeSigning.Dlib.dll /dmdf C:\path\metadata.json $f
# Then both .exe files, the installer and its uninstaller are signed. See docs\SIGNING.md.
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches.Groups[1].Value
$name = "hearsay-$version-windows-x64"
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist $name
$sign = $env:HEARSAY_SIGN_COMMAND

function Invoke-Sign([string]$file) {
    if (-not $sign) { return }
    $cmd = $sign.Replace('$f', "`"$file`"")
    Write-Host "Signing $file"
    cmd /c $cmd
    if ($LASTEXITCODE -ne 0) { throw "signing failed: $file" }
}

if (-not $SkipBuild) {
    Write-Host "Building Hearsay $version for Windows..."
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    cargo test --release --locked
    if ($LASTEXITCODE -ne 0) { throw "tests failed" }
}
foreach ($exe in 'hearsay.exe', 'hearsayw.exe') { Invoke-Sign (Join-Path $root "target\release\$exe") }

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
if ($sign) {
    # Inno Setup uses $f for the file too; it signs the installer and uninstaller.
    $isccArgs = @("/DSign", "/Shearsaysign=$sign") + $isccArgs
}
& $iscc @isccArgs
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
$setup = Join-Path $dist "$name-setup.exe"

foreach ($f in $setup, $zip) {
    $hash = (Get-FileHash -Algorithm SHA256 $f).Hash.ToLower()
    "$hash  $(Split-Path -Leaf $f)" | Set-Content -Encoding ascii "$f.sha256"
    Write-Host "Built $f"
}
if (-not $sign) { Write-Host "(unsigned: set HEARSAY_SIGN_COMMAND to sign; see docs\SIGNING.md)" }
