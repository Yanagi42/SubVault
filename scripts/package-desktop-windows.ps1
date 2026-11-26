# Build standalone single-file SubVault.exe (Windows WebView2 desktop app).
param(
    [switch]$InstallToDesktop
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$DesktopManifest = Join-Path $Root "desktop\Cargo.toml"
$TargetDir = Join-Path $Root "desktop\target"
$DistDir = Join-Path $Root "dist"

$GitSha = $env:SUBVAULT_GIT_SHA
if ([string]::IsNullOrWhiteSpace($GitSha)) {
    try {
        $GitSha = (git -C $Root rev-parse --short=12 HEAD 2>$null).Trim()
    } catch {
        $GitSha = "unknown"
    }
}
if ([string]::IsNullOrWhiteSpace($GitSha)) { $GitSha = "unknown" }

$Dirty = ""
try {
    $Status = git -C $Root status --porcelain 2>$null
    if ($Status) { $Dirty = "-dirty" }
} catch {}
$env:SUBVAULT_GIT_SHA = "$GitSha$Dirty"

Write-Host "==> Building SubVault Desktop single-file app (git=$($env:SUBVAULT_GIT_SHA))..."
cargo build --release --manifest-path $DesktopManifest --target-dir $TargetDir
if ($LASTEXITCODE -ne 0) { throw "cargo build for subvault-desktop failed" }

$BuiltExe = Join-Path $TargetDir "release\SubVault.exe"
if (-not (Test-Path $BuiltExe)) {
    throw "Expected compiled binary at $BuiltExe"
}

Write-Host "==> Running headless self-test..."
$SelfTestOut = & $BuiltExe --self-test 2>&1 | Out-String
$SelfTestRc = $LASTEXITCODE
if (-not [string]::IsNullOrWhiteSpace($SelfTestOut)) {
    Write-Host $SelfTestOut.TrimEnd()
}
if ($SelfTestRc -ne 0) { throw "SubVault.exe --self-test failed (exit=$SelfTestRc)" }

New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
$DistExe = Join-Path $DistDir "SubVault.exe"
Copy-Item -Force -Path $BuiltExe -Destination $DistExe

if ($InstallToDesktop) {
    $DesktopDir = [Environment]::GetFolderPath("Desktop")
    $DesktopExe = Join-Path $DesktopDir "SubVault.exe"
    Copy-Item -Force -Path $DistExe -Destination $DesktopExe
    Write-Host "==> Deployed to Desktop: $DesktopExe"
}

$Item = Get-Item $DistExe
$Sha256 = (Get-FileHash -Path $DistExe -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host ""
Write-Host "SubVault Desktop artifact ready:"
Write-Host "  Path:   $($Item.FullName)"
Write-Host "  Size:   $([Math]::Round($Item.Length / 1MB, 2)) MB ($($Item.Length) bytes)"
Write-Host "  SHA256: $Sha256"
