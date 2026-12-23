param(
    [string]$ConfigPath = (Join-Path $PSScriptRoot 'bench-targets.json'),
    [string]$OutJson = (Join-Path $PSScriptRoot 'results-windows-x64.json'),
    [string]$SandboxRoot = '',
    [string[]]$TargetIds = @(),
    [switch]$MergeExisting,
    [int]$Runs = 3,
    [int]$WarmupSec = 15,
    [int]$SampleSec = 60,
    [int]$IntervalMs = 500,
    [switch]$FetchMissing,
    [switch]$CleanupSandbox
)

$ErrorActionPreference = 'Stop'

if ([string]::IsNullOrWhiteSpace($SandboxRoot)) {
    $SandboxRoot = Join-Path $env:TEMP 'skive-bench-sandbox'
}

if (-not (Test-Path $ConfigPath)) {
    throw "Benchmark config not found: $ConfigPath"
}

$cfg = Get-Content -Path $ConfigPath -Raw | ConvertFrom-Json

# Filter targets if -TargetIds is supplied
$selectedTargets = @($cfg.targets)
if ($TargetIds -and $TargetIds.Count -gt 0) {
    $wanted = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    foreach ($tid in $TargetIds) {
        foreach ($part in ($tid -split ',')) {
            $trimmed = $part.Trim()
            if (-not [string]::IsNullOrWhiteSpace($trimmed)) {
                [void]$wanted.Add($trimmed)
            }
        }
    }
    $selectedTargets = @($cfg.targets | Where-Object { $wanted.Contains([string]$_.slug) })
    foreach ($slug in $wanted) {
        if (-not ($selectedTargets | Where-Object { [string]$_.slug -ieq $slug })) {
            throw "Requested target slug '$slug' not found in $ConfigPath"
        }
    }
}

if ($selectedTargets.Count -eq 0) {
    throw "No benchmark targets selected."
}

$dlDir = Join-Path $SandboxRoot 'downloads'
$appsDir = Join-Path $SandboxRoot 'apps'
$profilesRoot = Join-Path $SandboxRoot 'profiles'
New-Item -ItemType Directory -Force -Path $dlDir, $appsDir, $profilesRoot | Out-Null

# P/Invoke helper to collapse Skive via WM_KEYDOWN(VK_ESCAPE) when measuring collapsed idle mode
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;

public static class SkiveWindowControl {
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hWnd, StringBuilder sb, int max);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int L, T, R, B; }

    public static string CollapseSkiveByPid(uint targetPid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint pid;
            GetWindowThreadProcessId(h, out pid);
            if (pid == targetPid) {
                var sb = new StringBuilder(128);
                GetClassNameW(h, sb, 128);
                if (sb.ToString() == "SkiveWindowClass") {
                    found = h;
                    return false;
                }
            }
            return true;
        }, IntPtr.Zero);
        if (found == IntPtr.Zero) return "HWND_NOT_FOUND";
        RECT before;
        GetWindowRect(found, out before);
        PostMessageW(found, 0x0100, (IntPtr)0x1B, IntPtr.Zero);
        PostMessageW(found, 0x0101, (IntPtr)0x1B, IntPtr.Zero);
        System.Threading.Thread.Sleep(450);
        RECT after;
        GetWindowRect(found, out after);
        return string.Format("{0}x{1}->{2}x{3}", before.R - before.L, before.B - before.T, after.R - after.L, after.B - after.T);
    }

    public static string ExpandSkiveByPid(uint targetPid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint pid;
            GetWindowThreadProcessId(h, out pid);
            if (pid == targetPid) {
                var sb = new StringBuilder(128);
                GetClassNameW(h, sb, 128);
                if (sb.ToString() == "SkiveWindowClass") {
                    found = h;
                    return false;
                }
            }
            return true;
        }, IntPtr.Zero);
        if (found == IntPtr.Zero) return "HWND_NOT_FOUND";
        RECT before;
        GetWindowRect(found, out before);
        // WM_APP_WAKE_EXPAND = WM_APP (0x8000) + 12 = 0x800C
        PostMessageW(found, 0x800C, IntPtr.Zero, IntPtr.Zero);
        System.Threading.Thread.Sleep(450);
        RECT after;
        GetWindowRect(found, out after);
        return string.Format("{0}x{1}->{2}x{3}", before.R - before.L, before.B - before.T, after.R - after.L, after.B - after.T);
    }
}
'@

function Get-RunnerAncestorPids {
    $all = @(Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId)
    $map = @{}
    foreach ($p in $all) { $map[[uint32]$p.ProcessId] = [uint32]$p.ParentProcessId }
    $excluded = New-Object 'System.Collections.Generic.HashSet[uint32]'
    [uint32]$cur = [uint32]$PID
    for ($depth = 0; $depth -lt 24 -and $cur -gt 0; $depth++) {
        if (-not $excluded.Add($cur)) { break }
        if ($map.ContainsKey($cur)) { $cur = $map[$cur] } else { break }
    }
    return $excluded
}

$script:ExcludedPids = Get-RunnerAncestorPids

function Get-Percentile($Values, [double]$Pct) {
    $list = New-Object 'System.Collections.Generic.List[double]'
    if ($null -ne $Values) {
        foreach ($item in $Values) {
            if ($null -ne $item) { [void]$list.Add([double]$item) }
        }
    }
    if ($list.Count -eq 0) { return 0.0 }
    $list.Sort()
    if ($list.Count -eq 1) { return [math]::Round($list[0], 3) }
    $rank = ($Pct / 100.0) * ($list.Count - 1)
    $lo = [int][math]::Floor($rank)
    $hi = [int][math]::Ceiling($rank)
    if ($lo -eq $hi) { return [math]::Round($list[$lo], 3) }
    $frac = $rank - $lo
    return [math]::Round($list[$lo] + ($list[$hi] - $list[$lo]) * $frac, 3)
}

function Get-SummaryStats($Values) {
    $list = New-Object 'System.Collections.Generic.List[double]'
    if ($null -ne $Values) {
        foreach ($item in $Values) {
            if ($null -ne $item) { [void]$list.Add([double]$item) }
        }
    }
    if ($list.Count -eq 0) {
        return [ordered]@{ min = 0.0; median = 0.0; p95 = 0.0; max = 0.0 }
    }
    $list.Sort()
    $arr = $list.ToArray()
    return [ordered]@{
        min    = [math]::Round($arr[0], 3)
        median = Get-Percentile -Values $arr -Pct 50
        p95    = Get-Percentile -Values $arr -Pct 95
        max    = [math]::Round($arr[$arr.Length - 1], 3)
    }
}

function Get-TrackedProcessIds([uint32]$RootPid, [string]$ProfileMarker, [string]$AppDir) {
    $all = @(Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CommandLine, ExecutablePath)
    $ids = New-Object 'System.Collections.Generic.HashSet[uint32]'
    $queue = New-Object 'System.Collections.Generic.Queue[uint32]'

    if (-not $script:ExcludedPids.Contains($RootPid)) {
        if ($all | Where-Object { [uint32]$_.ProcessId -eq $RootPid }) {
            [void]$ids.Add($RootPid)
            $queue.Enqueue($RootPid)
        }
    }

    foreach ($p in $all) {
        $pidU = [uint32]$p.ProcessId
        if ($script:ExcludedPids.Contains($pidU)) { continue }
        $cmd = [string]$p.CommandLine
        $exeP = [string]$p.ExecutablePath
        $matchesAppDir = (-not [string]::IsNullOrEmpty($exeP)) -and $exeP.StartsWith($AppDir, [StringComparison]::OrdinalIgnoreCase)
        $matchesProfile = (-not [string]::IsNullOrEmpty($cmd)) -and ($cmd.IndexOf($ProfileMarker, [StringComparison]::OrdinalIgnoreCase) -ge 0)
        if ($matchesAppDir -or $matchesProfile) {
            if ($ids.Add($pidU)) { $queue.Enqueue($pidU) }
        }
    }

    while ($queue.Count -gt 0) {
        $cur = $queue.Dequeue()
        foreach ($p in $all) {
            $pidU = [uint32]$p.ProcessId
            if ($script:ExcludedPids.Contains($pidU)) { continue }
            if ([uint32]$p.ParentProcessId -eq $cur) {
                if ($ids.Add($pidU)) { $queue.Enqueue($pidU) }
            }
        }
    }

    return @($ids)
}

function Sample-ProcessTree([uint32]$RootPid, [string]$ProfileMarker, [string]$AppDir) {
    $ids = @(Get-TrackedProcessIds -RootPid $RootPid -ProfileMarker $ProfileMarker -AppDir $AppDir)
    if ($ids.Count -eq 0) {
        return [ordered]@{
            pids           = @()
            process_count  = 0
            priv_ws_mb     = 0.0
            priv_commit_mb = 0.0
            total_ws_mb    = 0.0
            threads        = 0
            handles        = 0
            cpu_ms_by_pid  = @{}
        }
    }

    $filter = ($ids | ForEach-Object { "IDProcess = $_" }) -join ' OR '
    $perf = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $filter)

    $wsPriv = 0.0
    $privCommit = 0.0
    $wsTotal = 0.0
    $threads = 0
    $handles = 0
    $cpuMap = @{}

    foreach ($row in $perf) {
        $wsPriv += [double]$row.WorkingSetPrivate
        $privCommit += [double]$row.PrivateBytes
        $wsTotal += [double]$row.WorkingSet
        $threads += [int]$row.ThreadCount
        $handles += [int]$row.HandleCount
    }

    foreach ($id in $ids) {
        try {
            $pr = [System.Diagnostics.Process]::GetProcessById([int]$id)
            $cpuMap[$id] = [double]$pr.TotalProcessorTime.TotalMilliseconds
        } catch {}
    }

    return [ordered]@{
        pids           = $ids
        process_count  = $ids.Count
        priv_ws_mb     = $wsPriv / 1MB
        priv_commit_mb = $privCommit / 1MB
        total_ws_mb    = $wsTotal / 1MB
        threads        = $threads
        handles        = $handles
        cpu_ms_by_pid  = $cpuMap
    }
}

# Hardware metadata (sanitized: zero local usernames or workspace paths)
$osCim = Get-CimInstance Win32_OperatingSystem
$cpuCim = Get-CimInstance Win32_Processor | Select-Object -First 1
$gpuCim = Get-CimInstance Win32_VideoController | Select-Object -First 1
$logicalCores = [int]$cpuCim.NumberOfLogicalProcessors

Write-Host "Host: $($osCim.Caption) Build $($osCim.BuildNumber) | $($cpuCim.Name.Trim()) ($logicalCores threads) | $([math]::Round($osCim.TotalVisibleMemorySize / 1MB, 1)) GB RAM"
Write-Host "Selected targets: $(($selectedTargets | ForEach-Object { $_.slug }) -join ', ')"

# Verify staged binaries & hashes
$targetMeta = @{}
foreach ($t in $selectedTargets) {
    $appFolder = Join-Path $appsDir $t.app_dir_name
    $exePath = Join-Path $appFolder $t.exe_rel_path
    $dlPath = Join-Path $dlDir $t.download_asset

    if ((-not (Test-Path $exePath)) -and $FetchMissing) {
        if (-not (Test-Path $dlPath)) {
            Write-Host "Downloading $($t.download_asset)..."
            & curl.exe -fsSL --retry 2 -o $dlPath $t.download_url
            if ($LASTEXITCODE -ne 0) { throw "Failed to download $($t.download_url)" }
        }
        New-Item -ItemType Directory -Force -Path $appFolder | Out-Null
        if ($dlPath.EndsWith('.zip')) {
            Expand-Archive -Path $dlPath -DestinationPath $appFolder -Force
        } else {
            Copy-Item $dlPath (Join-Path $appFolder $t.download_asset) -Force
        }
    }

    if (-not (Test-Path $exePath)) {
        throw "Target executable not staged: $exePath (re-run with -FetchMissing or stage downloads first)"
    }

    if (Test-Path $dlPath) {
        $actualSha = (Get-FileHash -Path $dlPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($t.sha256 -and ($actualSha -ne $t.sha256.ToLowerInvariant())) {
            throw "SHA-256 mismatch for $($t.download_asset): expected $($t.sha256), got $actualSha"
        }
        $actualDlBytes = [int64](Get-Item $dlPath).Length
    } else {
        $actualSha = if ($t.sha256) { [string]$t.sha256 } else { (Get-FileHash -Path $exePath -Algorithm SHA256).Hash.ToLowerInvariant() }
        $actualDlBytes = [int64]$t.download_bytes
    }

    $appFiles = @(Get-ChildItem -Path $appFolder -Recurse -File)
    $installedBytes = [int64](($appFiles | Measure-Object -Property Length -Sum).Sum)
    $targetMeta[$t.slug] = [ordered]@{
        app_folder      = $appFolder
        exe_path        = $exePath
        sha256          = $actualSha
        download_bytes  = $actualDlBytes
        installed_bytes = $installedBytes
        file_count      = $appFiles.Count
    }
}

$measuredAtUtc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
$results = New-Object System.Collections.ArrayList

foreach ($t in $selectedTargets) {
    $meta = $targetMeta[$t.slug]
    $runRecords = New-Object System.Collections.ArrayList

    $allPrivWs = New-Object System.Collections.Generic.List[double]
    $allPrivCommit = New-Object System.Collections.Generic.List[double]
    $allTotalWs = New-Object System.Collections.Generic.List[double]
    $allProcs = New-Object System.Collections.Generic.List[double]
    $allThreads = New-Object System.Collections.Generic.List[double]
    $allHandles = New-Object System.Collections.Generic.List[double]
    $allIdleCpuPct = New-Object System.Collections.Generic.List[double]
    $allStartupCpuMs = New-Object System.Collections.Generic.List[double]

    for ($runIdx = 1; $runIdx -le $Runs; $runIdx++) {
        $marker = "bench-$($t.slug)-r$runIdx-$(Get-Random -Minimum 1000 -Maximum 9999)"
        $profDir = Join-Path $profilesRoot $marker
        $up = Join-Path $profDir 'up'
        $ad = Join-Path $profDir 'ad'
        $la = Join-Path $profDir 'la'
        $xdg = Join-Path $profDir 'xdg'
        $xdgd = Join-Path $profDir 'xdgd'
        $wv2 = Join-Path $profDir 'wv2'
        $skiveD = Join-Path $profDir 'skive'
        $dn = Join-Path $profDir 'dn'
        $tmp = Join-Path $profDir 'tmp'
        New-Item -ItemType Directory -Force -Path $up, $ad, $la, $xdg, $xdgd, $wv2, $skiveD, $dn, $tmp | Out-Null

        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $meta.exe_path
        $psi.WorkingDirectory = $meta.app_folder
        $psi.UseShellExecute = $false
        $psi.EnvironmentVariables['USERPROFILE'] = $up
        $psi.EnvironmentVariables['APPDATA'] = $ad
        $psi.EnvironmentVariables['LOCALAPPDATA'] = $la
        $psi.EnvironmentVariables['HOME'] = $up
        $psi.EnvironmentVariables['XDG_CONFIG_HOME'] = $xdg
        $psi.EnvironmentVariables['XDG_DATA_HOME'] = $xdgd
        $psi.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = $wv2
        $psi.EnvironmentVariables['SKIVE_DATA_DIR'] = $skiveD
        $psi.EnvironmentVariables['DOTNET_BUNDLE_EXTRACT_BASE_DIR'] = $dn
        $psi.EnvironmentVariables['TEMP'] = $tmp
        $psi.EnvironmentVariables['TMP'] = $tmp

        Write-Host "[$($t.slug)] Run $runIdx/$Runs starting (warmup ${WarmupSec}s + sample ${SampleSec}s)..."
        $proc = [System.Diagnostics.Process]::Start($psi)
        $rootPid = [uint32]$proc.Id

        # Warmup phase: sample CPU peaks at 500ms so ephemeral startup children are counted cleanly
        $warmupCpuMax = @{}
        $collapseNote = $null
        $collapseAttempted = $false
        $shouldCollapse = [bool]$t.collapse_skive_notch
        $shouldExpand = [bool]$t.expand_skive_notch
        $warmupSw = [System.Diagnostics.Stopwatch]::StartNew()
        while ($warmupSw.Elapsed.TotalSeconds -lt $WarmupSec) {
            if (($shouldCollapse -or $shouldExpand) -and (-not $collapseAttempted) -and ($warmupSw.Elapsed.TotalSeconds -ge 3.5)) {
                $collapseAttempted = $true
                if ($shouldExpand) {
                    $collapseNote = [SkiveWindowControl]::ExpandSkiveByPid($rootPid)
                    Write-Host "  [$($t.slug)] Run $runIdx expand transition: $collapseNote"
                } else {
                    $collapseNote = [SkiveWindowControl]::CollapseSkiveByPid($rootPid)
                    Write-Host "  [$($t.slug)] Run $runIdx collapse transition: $collapseNote"
                }
            }
            $wSnap = Sample-ProcessTree -RootPid $rootPid -ProfileMarker $marker -AppDir $meta.app_folder
            foreach ($k in $wSnap.cpu_ms_by_pid.Keys) {
                $val = [double]$wSnap.cpu_ms_by_pid[$k]
                if (-not $warmupCpuMax.ContainsKey($k) -or $val -gt $warmupCpuMax[$k]) {
                    $warmupCpuMax[$k] = $val
                }
            }
            Start-Sleep -Milliseconds $IntervalMs
        }

        $baselineSnap = Sample-ProcessTree -RootPid $rootPid -ProfileMarker $marker -AppDir $meta.app_folder
        if ($baselineSnap.process_count -eq 0) {
            throw "[$($t.slug)] Run $runIdx exited during warmup (process_count == 0)"
        }

        $cpuBaseline = @{}
        $cpuSteadyMax = @{}
        foreach ($k in $baselineSnap.cpu_ms_by_pid.Keys) {
            $val = [double]$baselineSnap.cpu_ms_by_pid[$k]
            if (-not $warmupCpuMax.ContainsKey($k) -or $val -gt $warmupCpuMax[$k]) {
                $warmupCpuMax[$k] = $val
            }
            $cpuBaseline[$k] = $val
            $cpuSteadyMax[$k] = $val
        }

        $startupCpuMs = 0.0
        foreach ($k in $warmupCpuMax.Keys) { $startupCpuMs += [double]$warmupCpuMax[$k] }

        # Steady-state measurement window
        $rPrivWs = New-Object System.Collections.Generic.List[double]
        $rPrivCommit = New-Object System.Collections.Generic.List[double]
        $rTotalWs = New-Object System.Collections.Generic.List[double]
        $rProcs = New-Object System.Collections.Generic.List[double]
        $rThreads = New-Object System.Collections.Generic.List[double]
        $rHandles = New-Object System.Collections.Generic.List[double]

        $sampleSw = [System.Diagnostics.Stopwatch]::StartNew()
        while ($sampleSw.Elapsed.TotalSeconds -lt $SampleSec) {
            $tickStart = $sampleSw.ElapsedMilliseconds
            $snap = Sample-ProcessTree -RootPid $rootPid -ProfileMarker $marker -AppDir $meta.app_folder
            if ($snap.process_count -gt 0) {
                $rPrivWs.Add([double]$snap.priv_ws_mb)
                $rPrivCommit.Add([double]$snap.priv_commit_mb)
                $rTotalWs.Add([double]$snap.total_ws_mb)
                $rProcs.Add([double]$snap.process_count)
                $rThreads.Add([double]$snap.threads)
                $rHandles.Add([double]$snap.handles)

                $allPrivWs.Add([double]$snap.priv_ws_mb)
                $allPrivCommit.Add([double]$snap.priv_commit_mb)
                $allTotalWs.Add([double]$snap.total_ws_mb)
                $allProcs.Add([double]$snap.process_count)
                $allThreads.Add([double]$snap.threads)
                $allHandles.Add([double]$snap.handles)

                foreach ($k in $snap.cpu_ms_by_pid.Keys) {
                    $val = [double]$snap.cpu_ms_by_pid[$k]
                    if (-not $cpuSteadyMax.ContainsKey($k) -or $val -gt $cpuSteadyMax[$k]) {
                        $cpuSteadyMax[$k] = $val
                    }
                }
            }
            $spent = $sampleSw.ElapsedMilliseconds - $tickStart
            $remain = $IntervalMs - $spent
            if ($remain -gt 15) {
                Start-Sleep -Milliseconds ([int]$remain)
            }
        }
        $sampleSw.Stop()
        $wallMs = [math]::Max(1.0, [double]$sampleSw.Elapsed.TotalMilliseconds)

        $steadyDeltaCpuMs = 0.0
        foreach ($k in $cpuSteadyMax.Keys) {
            $base = if ($cpuBaseline.ContainsKey($k)) { [double]$cpuBaseline[$k] } else { 0.0 }
            $d = [double]$cpuSteadyMax[$k] - $base
            if ($d -gt 0.0) { $steadyDeltaCpuMs += $d }
        }
        $idleCpuPct = ($steadyDeltaCpuMs / ($wallMs * $logicalCores)) * 100.0
        $allIdleCpuPct.Add($idleCpuPct)
        $allStartupCpuMs.Add($startupCpuMs)

        # Tear down full tracked process tree cleanly
        $teardownIds = Get-TrackedProcessIds -RootPid $rootPid -ProfileMarker $marker -AppDir $meta.app_folder
        foreach ($id in $teardownIds) {
            Stop-Process -Id ([int]$id) -Force -ErrorAction SilentlyContinue
        }
        Start-Sleep -Seconds 2
        Remove-Item -Recurse -Force $profDir -ErrorAction SilentlyContinue

        $privWsStats = Get-SummaryStats -Values $rPrivWs
        $privCommitStats = Get-SummaryStats -Values $rPrivCommit
        $runRecord = [ordered]@{
            run               = $runIdx
            samples           = $rPrivWs.Count
            wall_ms           = [math]::Round($wallMs, 1)
            collapse_state    = $collapseNote
            startup_cpu_ms    = [math]::Round($startupCpuMs, 2)
            steady_cpu_ms     = [math]::Round($steadyDeltaCpuMs, 2)
            idle_cpu_pct      = [math]::Round($idleCpuPct, 4)
            priv_ws_mb        = $privWsStats
            priv_commit_mb    = $privCommitStats
            procs_median      = Get-Percentile -Values $rProcs -Pct 50
            procs_max         = Get-Percentile -Values $rProcs -Pct 100
            threads_median    = Get-Percentile -Values $rThreads -Pct 50
            handles_median    = Get-Percentile -Values $rHandles -Pct 50
        }
        [void]$runRecords.Add($runRecord)
        Write-Host ("  Run {0}: samples={1} priv_ws_med={2}MB priv_commit_med={3}MB idle_cpu={4}% procs={5}" -f `
            $runIdx, $runRecord.samples, $privWsStats.median, $privCommitStats.median, $runRecord.idle_cpu_pct, $runRecord.procs_median)
        Start-Sleep -Seconds 2
    }

    $sumPrivWs = Get-SummaryStats -Values $allPrivWs
    $sumPrivCommit = Get-SummaryStats -Values $allPrivCommit
    $sumTotalWs = Get-SummaryStats -Values $allTotalWs
    $sumIdleCpu = Get-SummaryStats -Values $allIdleCpuPct
    $sumStartupCpu = Get-SummaryStats -Values $allStartupCpuMs
    $sumProcs = Get-SummaryStats -Values $allProcs
    $sumThreads = Get-SummaryStats -Values $allThreads
    $sumHandles = Get-SummaryStats -Values $allHandles

    $entry = [ordered]@{
        slug                = $t.slug
        name                = $t.display_name
        repo                = $t.repo
        version             = $t.version
        stack               = $t.stack
        providers_supported = $t.providers_supported
        highlight           = [bool]$t.highlight
        measured_at_utc     = $measuredAtUtc
        artifact            = [ordered]@{
            filename        = $t.download_asset
            url             = $t.download_url
            sha256          = $meta.sha256
            download_bytes  = $meta.download_bytes
            download_mb     = [math]::Round($meta.download_bytes / 1MB, 2)
            installed_bytes = $meta.installed_bytes
            installed_mb    = [math]::Round($meta.installed_bytes / 1MB, 2)
            file_count      = $meta.file_count
        }
        summary             = [ordered]@{
            total_samples  = $allPrivWs.Count
            priv_ws_mb     = $sumPrivWs
            priv_commit_mb = $sumPrivCommit
            total_ws_mb    = $sumTotalWs
            idle_cpu_pct   = $sumIdleCpu
            startup_cpu_ms = $sumStartupCpu
            processes      = $sumProcs
            threads        = $sumThreads
            handles        = $sumHandles
        }
        runs                = $runRecords
    }
    [void]$results.Add($entry)
}

$finalTargets = New-Object System.Collections.ArrayList
$baselineGeneratedAt = $null

if ($MergeExisting -and (Test-Path $OutJson)) {
    $existingDoc = Get-Content -Path $OutJson -Raw | ConvertFrom-Json
    $baselineGeneratedAt = [string]$existingDoc.generated_at_utc
    $measuredSlugs = New-Object 'System.Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
    $replacesLegacyBrim = $false
    foreach ($r in $results) {
        [void]$measuredSlugs.Add([string]$r.slug)
        if ([string]$r.slug -like 'skive-*') {
            $replacesLegacyBrim = $true
        }
    }

    # Newly measured Skive entries first
    foreach ($r in $results) {
        [void]$finalTargets.Add($r)
    }

    # Preserve existing verified competitor rows (and drop superseded brim-* rows when Skive rows replace them)
    foreach ($old in $existingDoc.targets) {
        $oldSlug = [string]$old.slug
        if ($measuredSlugs.Contains($oldSlug)) {
            continue
        }
        if ($replacesLegacyBrim -and ($oldSlug -eq 'brim-collapsed' -or $oldSlug -eq 'brim-expanded')) {
            continue
        }
        [void]$finalTargets.Add($old)
    }
    Write-Host "Merged $($results.Count) new target(s) with $($finalTargets.Count - $results.Count) preserved baseline row(s) from $baselineGeneratedAt"
} else {
    foreach ($r in $results) {
        [void]$finalTargets.Add($r)
    }
}

$methodologyObj = [ordered]@{
    runs_per_target         = $Runs
    warmup_seconds          = $WarmupSec
    sample_window_seconds   = $SampleSec
    sample_interval_ms      = $IntervalMs
    accounting_scope        = 'Full recursive Win32 process tree + isolated WEBVIEW2_USER_DATA_FOLDER / app-directory child matching'
    state_mode              = 'Unauthenticated cold-idle in isolated USERPROFILE/APPDATA/LOCALAPPDATA/WEBVIEW2_USER_DATA_FOLDER per run'
    skive_collapsed_trigger = 'PostMessageW WM_KEYDOWN/WM_KEYUP VK_ESCAPE (0x1B) after splash finish (~3.5s) to engage compact_idle notch'
}
if ($baselineGeneratedAt) {
    $methodologyObj['baseline_merged_from_utc'] = $baselineGeneratedAt
    $methodologyObj['skive_measured_at_utc'] = $measuredAtUtc
}

$environmentObj = [ordered]@{
    os             = $osCim.Caption.Trim()
    os_build       = [string]$osCim.BuildNumber
    arch           = [string]$osCim.OSArchitecture
    cpu            = ($cpuCim.Name -replace '\s+', ' ').Trim()
    physical_cores = [int]$cpuCim.NumberOfCores
    logical_cores  = $logicalCores
    ram_gb         = [math]::Round($osCim.TotalVisibleMemorySize / 1MB, 1)
    gpu            = [string]$gpuCim.Name
}

$outDoc = [ordered]@{
    schema_version   = 1
    generated_at_utc = $measuredAtUtc
    methodology      = $methodologyObj
    environment      = $environmentObj
    targets          = $finalTargets
}

$outDir = Split-Path -Parent $OutJson
if ($outDir) { New-Item -ItemType Directory -Force -Path $outDir | Out-Null }
$jsonText = (($outDoc | ConvertTo-Json -Depth 10).Replace('\u003e', '>').Replace("`r`n", "`n")) + "`n"
[System.IO.File]::WriteAllText($OutJson, $jsonText)
Write-Host "Saved benchmark results to $OutJson"

if ($CleanupSandbox) {
    Remove-Item -Recurse -Force $SandboxRoot -ErrorAction SilentlyContinue
    Write-Host "Cleaned sandbox root $SandboxRoot"
}
