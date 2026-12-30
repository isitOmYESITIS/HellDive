<#
.SYNOPSIS
    Downloads, SHA-256 verifies, and optionally launches a HellDive Windows installer.

.DESCRIPTION
    Windows x64 only. Fetches the selected release asset (WiX MSI or NSIS setup)
    and SHA256SUMS from https://github.com/isitOmYESITIS/HellDive/releases over
    HTTPS (TLS 1.2+), verifies the SHA-256 checksum strictly before running any
    installer, and refuses to proceed on a missing or mismatched checksum.

.PARAMETER Version
    GitHub release tag (e.g. "v0.1.0") or "latest". Defaults to "latest".

.PARAMETER Installer
    Installer format: "msi" (default) or "nsis".

.PARAMETER VerifyOnly
    Download and verify the SHA-256 checksum without launching the installer.

.PARAMETER Silent
    Launch the verified installer silently (/qn for MSI, /S for NSIS).
#>
[CmdletBinding()]
param(
    [string]$Version = "latest",
    [ValidateSet("msi", "nsis")]
    [string]$Installer = "msi",
    [switch]$VerifyOnly,
    [switch]$Silent
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw "HellDive supports Windows 10 (2004+) and Windows 11 x64 only."
}
if (-not [Environment]::Is64BitOperatingSystem) {
    throw "HellDive currently targets 64-bit Windows (x86_64)."
}

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo = "isitOmYESITIS/HellDive"
$ApiUrl = if ($Version -eq "latest") {
    "https://api.github.com/repos/$Repo/releases/latest"
} else {
    $CleanTag = $Version.Trim()
    if ($CleanTag -notmatch '^[A-Za-z0-9._-]+$') {
        throw "Invalid release version tag: $Version"
    }
    "https://api.github.com/repos/$Repo/releases/tags/$CleanTag"
}

$Headers = @{ "User-Agent" = "HellDive-Installer/1.0" }
Write-Host "Fetching release metadata from $ApiUrl ..."
$Release = Invoke-RestMethod -Uri $ApiUrl -Headers $Headers -Method Get

$AssetPattern = if ($Installer -eq "msi") { '_x64_en-US\.msi$' } else { '_x64-setup\.exe$' }
$InstallerAsset = $Release.assets | Where-Object { $_.name -match $AssetPattern } | Select-Object -First 1
$SumsAsset = $Release.assets | Where-Object { $_.name -eq "SHA256SUMS" } | Select-Object -First 1

if (-not $InstallerAsset) {
    throw "No $Installer x64 asset found in release $($Release.tag_name)."
}
if (-not $SumsAsset) {
    throw "Release $($Release.tag_name) is missing SHA256SUMS; refusing unverified install."
}

foreach ($Asset in @($InstallerAsset, $SumsAsset)) {
    if ($Asset.browser_download_url -notmatch '^https://github\.com/isitOmYESITIS/HellDive/releases/download/') {
        throw "Unexpected download URL rejected: $($Asset.browser_download_url)"
    }
}

$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("helldive-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TempDir | Out-Null

try {
    $InstallerPath = Join-Path $TempDir $InstallerAsset.name
    $SumsPath = Join-Path $TempDir "SHA256SUMS"

    Write-Host "Downloading $($InstallerAsset.name) ..."
    Invoke-WebRequest -Uri $InstallerAsset.browser_download_url -Headers $Headers -OutFile $InstallerPath -UseBasicParsing
    Invoke-WebRequest -Uri $SumsAsset.browser_download_url -Headers $Headers -OutFile $SumsPath -UseBasicParsing

    $ExpectedHash = $null
    foreach ($Line in (Get-Content -Path $SumsPath)) {
        if ($Line -match '^\s*([0-9A-Fa-f]{64})\s+\*?(.+?)\s*$') {
            $FileName = [System.IO.Path]::GetFileName($Matches[2])
            if ($FileName -eq $InstallerAsset.name) {
                $ExpectedHash = $Matches[1].ToUpperInvariant()
                break
            }
        }
    }

    if (-not $ExpectedHash) {
        throw "SHA256SUMS does not list $($InstallerAsset.name); refusing to run installer."
    }

    $ActualHash = (Get-FileHash -Path $InstallerPath -Algorithm SHA256).Hash.ToUpperInvariant()
    if ($ActualHash -ne $ExpectedHash) {
        throw "SHA-256 mismatch for $($InstallerAsset.name)! Expected $ExpectedHash, got $ActualHash."
    }

    Write-Host "Verified SHA-256: $ActualHash" -ForegroundColor Green

    if ($VerifyOnly) {
        Write-Host "VerifyOnly set; leaving verified file at: $InstallerPath"
        return
    }

    if ($Installer -eq "msi") {
        $MsiArgs = if ($Silent) { "/i `"$InstallerPath`" /qn" } else { "/i `"$InstallerPath`"" }
        $Proc = Start-Process -FilePath "msiexec.exe" -ArgumentList $MsiArgs -Wait -PassThru
    } else {
        $NsisArgs = if ($Silent) { "/S" } else { "" }
        if ($NsisArgs) {
            $Proc = Start-Process -FilePath $InstallerPath -ArgumentList $NsisArgs -Wait -PassThru
        } else {
            $Proc = Start-Process -FilePath $InstallerPath -Wait -PassThru
        }
    }

    if ($Proc.ExitCode -ne 0) {
        throw "Installer exited with code $($Proc.ExitCode)."
    }
    Write-Host "HellDive $($Release.tag_name) installed cleanly." -ForegroundColor Green
} finally {
    if (-not $VerifyOnly -and (Test-Path $TempDir)) {
        Remove-Item -Path $TempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
