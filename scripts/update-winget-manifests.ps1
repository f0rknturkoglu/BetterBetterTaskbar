param(
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$InstallerSha256
)

$ErrorActionPreference = "Stop"
$cleanVer = $Version.TrimStart('v', 'V')
$sha = $InstallerSha256.Trim().ToUpperInvariant()
$dir = Join-Path $PSScriptRoot "..\packaging\winget"

$files = @(
    "f0rknturkoglu.BBTaskbar.yaml",
    "f0rknturkoglu.BBTaskbar.installer.yaml",
    "f0rknturkoglu.BBTaskbar.locale.en-US.yaml"
)

foreach ($f in $files) {
    $path = Join-Path $dir $f
    $txt = Get-Content $path -Raw
    $txt = $txt -replace "PackageVersion:\s*\S+", "PackageVersion: $cleanVer"
    $txt = $txt -replace "download/v[^/]+/BBTaskbar-Setup-[^`r`n]+", "download/v$cleanVer/BBTaskbar-Setup-$cleanVer-x64.exe"
    $txt = $txt -replace "InstallerSha256:\s*[0-9A-Fa-f]{64}", "InstallerSha256: $sha"
    $txt = $txt -replace "releases/tag/v\S+", "releases/tag/v$cleanVer"
    Set-Content -Path $path -Value $txt -NoNewline -Encoding UTF8
}

Write-Host "Updated WinGet manifests in $dir to v$cleanVer (SHA256=$sha)" -ForegroundColor Green
