<#
.SYNOPSIS
    Installs or updates BetterBetterTaskBar (BBTaskbar) cleanly and launches it.
.DESCRIPTION
    Stops any running BBTaskbar + watchdog instances gracefully, installs the binary
    to %LOCALAPPDATA%\BetterTaskbar\bettertaskbar.exe, creates a Start Menu shortcut,
    and starts BBTaskbar on your desktop.
#>
param(
    [switch]$DownloadLatest
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$TargetDir = Join-Path $env:LOCALAPPDATA "BetterTaskbar"
$TargetExe = Join-Path $TargetDir "bettertaskbar.exe"
$LocalDist = Join-Path $RepoRoot "dist\bettertaskbar.exe"

New-Item -ItemType Directory -Force -Path $TargetDir | Out-Null

$SourceExe = $LocalDist
if ($DownloadLatest) {
    Write-Host "Checking GitHub Releases for latest BBTaskbar..." -ForegroundColor Cyan
    $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/f0rknturkoglu/BetterBetterTaskbar/releases/latest" -Headers @{ "User-Agent" = "BBTaskbar-Installer" }
    $asset = $rel.assets | Where-Object { $_.name -eq "bettertaskbar.exe" } | Select-Object -First 1
    if (-not $asset) {
        throw "No bettertaskbar.exe asset found in release $($rel.tag_name)."
    }
    $TmpExe = Join-Path $env:TEMP "bbtaskbar-download.exe"
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $TmpExe
    $SourceExe = $TmpExe
    Write-Host "Downloaded $($rel.tag_name) cleanly." -ForegroundColor Green
}

if (-not (Test-Path $SourceExe)) {
    throw "Source executable not found at $SourceExe"
}

if (Test-Path $TargetExe) {
    & $TargetExe --quit 2>$null
    Start-Sleep -Seconds 2
}
Stop-Process -Name bettertaskbar -Force -ErrorAction SilentlyContinue
while (Get-Process bettertaskbar -ErrorAction SilentlyContinue) {
    Start-Sleep -Milliseconds 200
}

Copy-Item -Force $SourceExe $TargetExe
if ($SourceExe -ne $LocalDist -and (Test-Path (Split-Path $LocalDist))) {
    Copy-Item -Force $SourceExe $LocalDist
}

# Create Start Menu shortcut
$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$ShortcutPath = Join-Path $StartMenuDir "BBTaskbar.lnk"
$Shell = New-Object -ComObject WScript.Shell
$Lnk = $Shell.CreateShortcut($ShortcutPath)
$Lnk.TargetPath = $TargetExe
$Lnk.WorkingDirectory = $TargetDir
$Lnk.Description = "BetterBetterTaskBar (BBTaskbar)"
$Lnk.Save()

Start-Process $TargetExe
Write-Host "BBTaskbar installed and launched from $TargetExe" -ForegroundColor Green
