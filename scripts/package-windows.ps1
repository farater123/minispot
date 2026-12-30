# Build Windows release artifacts: a portable zip and (when Inno Setup is
# installed) an installer .exe with Start Menu / Desktop shortcuts.
#
# Usage: powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
param(
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

if (-not $Version) {
    $line = Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $line) { throw "Cannot read version from Cargo.toml" }
    $Version = $line.Matches[0].Groups[1].Value
}

cargo build --release -p minispot-player -p minispot-sync
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$Stage = Join-Path $Root "dist\minispot-$Version-windows-x64"
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $Stage "assets") | Out-Null

Copy-Item "target\release\player.exe" (Join-Path $Stage "minispot-player.exe")
Copy-Item "target\release\sync.exe" (Join-Path $Stage "minispot-sync.exe")
$docs = @("README.md", "README.en.md", "PRIVACY.md", "DISCLAIMER.md", "FAQ.md", "CHANGELOG.md", "LICENSE", "config.example.toml")
foreach ($doc in $docs) { Copy-Item $doc (Join-Path $Stage $doc) }
Copy-Item "assets\icon.png" (Join-Path $Stage "assets\icon.png")

# Never bundle yt-dlp or private data; fail early if something leaked in.
$forbidden = Get-ChildItem -Recurse -Force $Stage | Where-Object {
    $_.Name -in @("config.toml", "user_data.json", "session", "yt-dlp.exe", "yt-dlp", "library", "cache") -or
    $_.Name -like "*.log" -or $_.Name -like "*.session" -or $_.Name -like "*.mp3" -or $_.Name -like "*.m4a"
}
if ($forbidden) {
    $forbidden | ForEach-Object { Write-Error "Forbidden file in release: $($_.FullName)" }
    exit 1
}

$Zip = Join-Path $Root "dist\minispot-$Version-windows-x64.zip"
if (Test-Path $Zip) { Remove-Item -Force $Zip }
Compress-Archive -Path $Stage -DestinationPath $Zip
Write-Host "Built: $Zip"

$Iscc = $null
$cmd = Get-Command iscc.exe -ErrorAction SilentlyContinue
if ($cmd) { $Iscc = $cmd.Source }
if (-not $Iscc) {
    foreach ($candidate in @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles}\Inno Setup 6\ISCC.exe"
    )) {
        if (Test-Path $candidate) { $Iscc = $candidate; break }
    }
}
if ($Iscc) {
    & $Iscc "/DVersion=$Version" "/DSourceDir=$Stage" (Join-Path $Root "scripts\minispot.iss")
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed" }
    Write-Host "Built: dist\minispot-$Version-windows-x64-setup.exe"
} else {
    Write-Host "Inno Setup (ISCC.exe) not found - skipped installer .exe"
}
