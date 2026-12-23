<#
.SYNOPSIS
    Installs Skive and skive-cli on Windows.

.DESCRIPTION
    Builds `skive` and `skive-cli` from the local Cargo workspace (or downloads a GitHub Release
    when -Release is specified or Cargo is unavailable), installs binaries to
    %LOCALAPPDATA%\Skive\bin, adds a Start Menu shortcut, gracefully retires any legacy Brim
    instance/shortcut/Run entry/PATH entry while preserving %LOCALAPPDATA%\Brim user data for
    automatic migration, and optionally configures launch at sign-in.
#>
[CmdletBinding()]
param(
    [switch]$Release,
    [string]$Version = "latest",
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Skive\bin"),
    [switch]$Startup,
    [switch]$NoShortcut,
    [switch]$SkipPath,
    [switch]$Launch
)

$ErrorActionPreference = "Stop"

$RepoSlug = "Gariqz/skive"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = Split-Path -Parent $ScriptDir
$CargoManifest = Join-Path $RepoRoot "Cargo.toml"
$HasLocalWorkspace = Test-Path $CargoManifest
$CargoCmd = Get-Command cargo -ErrorAction SilentlyContinue

function Write-Step {
    param([string]$Message)
    Write-Host "==> $Message" -ForegroundColor Cyan
}

function Update-UserPathEntry {
    param(
        [string]$Entry,
        [string[]]$RemoveEntries = @()
    )
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    $parts = @()
    if (-not [string]::IsNullOrWhiteSpace($current)) {
        $parts = @($current.Split(";") | Where-Object { -not [string]::IsNullOrWhiteSpace($_) })
    }

    $removeNorm = @($RemoveEntries | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | ForEach-Object { $_.TrimEnd("\").ToLowerInvariant() })
    $entryNorm = $Entry.TrimEnd("\").ToLowerInvariant()

    $cleaned = New-Object System.Collections.Generic.List[string]
    $hasEntry = $false
    foreach ($p in $parts) {
        $norm = $p.TrimEnd("\").ToLowerInvariant()
        if ($removeNorm -contains $norm) {
            continue
        }
        if ($norm -eq $entryNorm) {
            if (-not $hasEntry) {
                $cleaned.Add($Entry)
                $hasEntry = $true
            }
            continue
        }
        $cleaned.Add($p)
    }

    if (-not $hasEntry) {
        $cleaned.Add($Entry)
    }

    $updated = ($cleaned -join ";")
    if ($updated -ne $current) {
        [Environment]::SetEnvironmentVariable("Path", $updated, "User")
        return (-not ($parts | Where-Object { $_.TrimEnd("\").ToLowerInvariant() -eq $entryNorm }))
    }
    return $false
}

function Stop-LegacyAndCurrentProcesses {
    foreach ($procName in @("skive", "brim")) {
        $running = Get-Process -Name $procName -ErrorAction SilentlyContinue
        if ($running) {
            Write-Step "Closing running $procName.exe process..."
            foreach ($p in $running) {
                try {
                    if ($p.MainWindowHandle -ne [IntPtr]::Zero) {
                        [void]$p.CloseMainWindow()
                    }
                } catch {}
            }
            Start-Sleep -Milliseconds 400
            Get-Process -Name $procName -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 150
        }
    }
}

function Clear-LegacyBrimIntegration {
    # Clean legacy Brim shortcut & Run entries without deleting %LOCALAPPDATA%\Brim user data
    $programsDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    $legacyShortcut = Join-Path $programsDir "Brim.lnk"
    if (Test-Path $legacyShortcut) {
        Remove-Item -LiteralPath $legacyShortcut -Force -ErrorAction SilentlyContinue
    }

    $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    if (Test-Path $runKey) {
        foreach ($legacyName in @("Brim", "AIUsageIsland")) {
            if ($null -ne (Get-ItemProperty -Path $runKey -Name $legacyName -ErrorAction SilentlyContinue)) {
                Remove-ItemProperty -Path $runKey -Name $legacyName -ErrorAction SilentlyContinue
            }
        }
    }

    $legacyUninstall = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Brim"
    if (Test-Path $legacyUninstall) {
        Remove-Item -Path $legacyUninstall -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Install-FromLocalBuild {
    param([string]$TargetBinDir)
    Write-Step "Building skive and skive-cli with Cargo (release)..."
    Push-Location $RepoRoot
    try {
        & cargo build --release --bin skive --bin skive-cli
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
    }

    $targetBase = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
        $env:CARGO_TARGET_DIR
    }
    else {
        Join-Path $RepoRoot "target"
    }
    $releaseDir = Join-Path $targetBase "release"

    foreach ($binName in @("skive.exe", "skive-cli.exe")) {
        $src = Join-Path $releaseDir $binName
        if (-not (Test-Path $src)) {
            throw "Expected built binary not found at $src"
        }
        Copy-Item -Path $src -Destination (Join-Path $TargetBinDir $binName) -Force
    }
}

function Install-FromGitHubRelease {
    param(
        [string]$TargetBinDir,
        [string]$ReleaseVersion
    )
    $apiUrl = if ($ReleaseVersion -eq "latest") {
        "https://api.github.com/repos/$RepoSlug/releases/latest"
    }
    else {
        $tag = if ($ReleaseVersion.StartsWith("v")) { $ReleaseVersion } else { "v$ReleaseVersion" }
        "https://api.github.com/repos/$RepoSlug/releases/tags/$tag"
    }

    Write-Step "Fetching Skive release metadata ($ReleaseVersion)..."
    $headers = @{ "User-Agent" = "skive-installer" }
    $release = Invoke-RestMethod -Uri $apiUrl -Headers $headers -Method Get

    $tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("skive-install-" + [System.Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

    try {
        $zipAsset = $release.assets | Where-Object {
            $_.name -match "windows" -and $_.name -match "\.zip$"
        } | Select-Object -First 1

        if ($null -ne $zipAsset) {
            $zipPath = Join-Path $tempRoot $zipAsset.name
            Write-Step "Downloading $($zipAsset.name)..."
            Invoke-WebRequest -Uri $zipAsset.browser_download_url -Headers $headers -OutFile $zipPath
            $extractDir = Join-Path $tempRoot "extract"
            Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force

            $skiveExe = Get-ChildItem -Path $extractDir -Recurse -Filter "skive.exe" | Select-Object -First 1
            $cliExe = Get-ChildItem -Path $extractDir -Recurse -Filter "skive-cli.exe" | Select-Object -First 1
            if ($null -eq $skiveExe -or $null -eq $cliExe) {
                throw "Release archive did not contain skive.exe and skive-cli.exe"
            }
            Copy-Item -Path $skiveExe.FullName -Destination (Join-Path $TargetBinDir "skive.exe") -Force
            Copy-Item -Path $cliExe.FullName -Destination (Join-Path $TargetBinDir "skive-cli.exe") -Force
            return
        }

        $skiveAsset = $release.assets | Where-Object { $_.name -ieq "skive.exe" } | Select-Object -First 1
        $cliAsset = $release.assets | Where-Object { $_.name -ieq "skive-cli.exe" } | Select-Object -First 1
        if ($null -eq $skiveAsset -or $null -eq $cliAsset) {
            throw "No compatible Windows release assets found in $($release.tag_name)"
        }

        Write-Step "Downloading skive.exe and skive-cli.exe..."
        Invoke-WebRequest -Uri $skiveAsset.browser_download_url -Headers $headers -OutFile (Join-Path $TargetBinDir "skive.exe")
        Invoke-WebRequest -Uri $cliAsset.browser_download_url -Headers $headers -OutFile (Join-Path $TargetBinDir "skive-cli.exe")
    }
    finally {
        if (Test-Path $tempRoot) {
            Remove-Item -Path $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Stop-LegacyAndCurrentProcesses
New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null

if (-not $Release -and $HasLocalWorkspace -and $null -ne $CargoCmd) {
    Install-FromLocalBuild -TargetBinDir $InstallDir
}
else {
    Install-FromGitHubRelease -TargetBinDir $InstallDir -ReleaseVersion $Version
}

Clear-LegacyBrimIntegration

$SkiveExePath = Join-Path $InstallDir "skive.exe"
$SkiveCliPath = Join-Path $InstallDir "skive-cli.exe"

if (-not $NoShortcut) {
    Write-Step "Creating Start Menu shortcut..."
    $programsDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    New-Item -ItemType Directory -Path $programsDir -Force | Out-Null
    $shortcutPath = Join-Path $programsDir "Skive.lnk"
    $wsh = New-Object -ComObject WScript.Shell
    $shortcut = $wsh.CreateShortcut($shortcutPath)
    $shortcut.TargetPath = $SkiveExePath
    $shortcut.WorkingDirectory = $InstallDir
    $shortcut.Description = "Skive - AI Coding Quota Monitor"
    $shortcut.IconLocation = "$SkiveExePath,0"
    $shortcut.Save()
}

if ($Startup) {
    Write-Step "Registering Skive to launch at Windows sign-in..."
    $runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
    if (-not (Test-Path $runKey)) {
        New-Item -Path $runKey -Force | Out-Null
    }
    Set-ItemProperty -Path $runKey -Name "Skive" -Value "`"$SkiveExePath`""
}

$pathUpdated = $false
if (-not $SkipPath) {
    $legacyBrimBin = Join-Path $env:LOCALAPPDATA "Brim\bin"
    $pathUpdated = Update-UserPathEntry -Entry $InstallDir -RemoveEntries @($legacyBrimBin)
}

Write-Host ""
Write-Host "Skive installed successfully." -ForegroundColor Green
Write-Host "  App binary : $SkiveExePath"
Write-Host "  CLI binary : $SkiveCliPath"
if ($pathUpdated) {
    Write-Host "  User PATH  : Added $InstallDir (open a new terminal to use 'skive-cli')"
}
Write-Host ""
Write-Host "Next steps:" -ForegroundColor Yellow
Write-Host "  1. Check provider discovery : & `"$SkiveCliPath`" doctor"
Write-Host "  2. Launch Skive             : Start-Process `"$SkiveExePath`""
Write-Host "  3. Config location          : %LOCALAPPDATA%\Skive\config.json"

if ($Launch) {
    Start-Process -FilePath $SkiveExePath
}
