#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Builds the per-user Windows .msi installer for SecretAgentPacer using WiX v5.
#>
[CmdletBinding()]
param(
    [string]$BuildDir = "target\release",
    [string]$OutputPath = "dist\SecretAgentPacer-windows-x64.msi",
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$ResolvedBuildDir = if ([System.IO.Path]::IsPathRooted($BuildDir)) {
    $BuildDir
} else {
    Join-Path $RepoRoot $BuildDir
}
$ResolvedOutput = if ([System.IO.Path]::IsPathRooted($OutputPath)) {
    $OutputPath
} else {
    Join-Path $RepoRoot $OutputPath
}

if ([string]::IsNullOrWhiteSpace($Version)) {
    $cargoToml = Get-Content -Raw (Join-Path $RepoRoot "Cargo.toml")
    if ($cargoToml -match '(?ms)\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        throw "Failed to parse [workspace.package] version from Cargo.toml"
    }
}

# MSI ProductVersion must be numeric major.minor.build(.revision)
$MsiVersion = ($Version -split '[-+]')[0]
if ($MsiVersion -notmatch '^\d+\.\d+\.\d+(\.\d+)?$') {
    throw "Invalid MSI version '$MsiVersion' derived from '$Version'"
}

$RequiredFiles = @(
    (Join-Path $ResolvedBuildDir "SecretAgentPacer.exe"),
    (Join-Path $ResolvedBuildDir "pacer.exe"),
    (Join-Path $RepoRoot "LICENSE"),
    (Join-Path $RepoRoot "README.md"),
    (Join-Path $RepoRoot "packaging\windows\AppIcon.ico"),
    (Join-Path $RepoRoot "packaging\windows\SecretAgentPacer.wxs")
)
foreach ($f in $RequiredFiles) {
    if (-not (Test-Path -LiteralPath $f)) {
        throw "Required input file not found: $f"
    }
}

$wixCmd = Get-Command wix -ErrorAction SilentlyContinue
if (-not $wixCmd) {
    throw "WiX CLI ('wix') not found on PATH. Install with: dotnet tool install --global wix --version 5.0.2"
}

$OutputDir = Split-Path -Parent $ResolvedOutput
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

$WxsPath = Join-Path $RepoRoot "packaging\windows\SecretAgentPacer.wxs"
$IconPath = Join-Path $RepoRoot "packaging\windows\AppIcon.ico"

Write-Host "Building $ResolvedOutput (version $MsiVersion)..."
& wix build $WxsPath `
    -arch x64 `
    -d "ProductVersion=$MsiVersion" `
    -d "BuildDir=$ResolvedBuildDir" `
    -d "RepoRoot=$RepoRoot" `
    -d "IconPath=$IconPath" `
    -o $ResolvedOutput

if ($LASTEXITCODE -ne 0) {
    throw "wix build failed with exit code $LASTEXITCODE"
}

$msiInfo = Get-Item -LiteralPath $ResolvedOutput
Write-Host "Built $($msiInfo.FullName) ($($msiInfo.Length) bytes)"
