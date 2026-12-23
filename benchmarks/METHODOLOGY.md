# Windows x64 Benchmark Methodology

This document records the measurement setup, telemetry definitions, candidate screening, and baseline-merging rules behind [`results-windows-x64.json`](./results-windows-x64.json) (schema version `1`).

All measurements come from [`bench-windows.ps1`](./bench-windows.ps1) running against the targets declared in [`bench-targets.json`](./bench-targets.json).

## Test Hardware and OS

| Property | Value |
| --- | --- |
| Operating System | `Microsoft Windows 11 Pro` (Build `26200`, `64-bit`) |
| Processor | `AMD Ryzen 7 9700X 8-Core Processor` (`8` physical cores, `16` logical threads) |
| System Memory | `31.1 GB` (`TotalVisibleMemorySize`) |
| GPU | `AMD Radeon(TM) Graphics` |

## Skive v0.4.0 Architecture Delta (Zero-WARP Direct2D Removal)

Prior `v0.3.0` builds (originally shipped as Brim) used Direct2D + WIC + DirectWrite for the live top-bar notch window, which initialized the Direct2D/D3D11/WARP graphics stack and allocated driver-backed surfaces even at idle. In **Skive v0.4.0**, the Windows notch (`skive.exe`) replaces Direct2D/WARP and WebView overhead with a pure Win32 GDI/DIB + DirectWrite CPU glyph pipeline presented via `UpdateLayeredWindow`.

Because this changes the runtime memory profile, thread count, and handle count materially, `skive-collapsed` and `skive-expanded` are re-measured fresh in `3 × 60 s` cold-idle runs against the `v0.4.0` release binary rather than reusing `v0.3.0` Brim figures.

## Measurement Protocol

Each target runs serially for `3` cold-idle trials with no concurrent benchmark targets active:

1. **Artifact staging and integrity verification:** Assets are downloaded from upstream GitHub Releases (or staged from local release build outputs for pre-tag verification) and verified via SHA-256 (`Get-FileHash -Algorithm SHA256`). Installed disk footprint (`installed_bytes` and `file_count`) sums every file inside the extracted application directory (`Get-ChildItem -Recurse -File`).
2. **Per-run sandbox isolation:** Before each run, [`bench-windows.ps1`](./bench-windows.ps1) creates an empty directory keyed by a unique marker (`bench-<slug>-r<run>-<rand>`) and assigns isolated environment variables:
   `USERPROFILE`, `APPDATA`, `LOCALAPPDATA`, `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `WEBVIEW2_USER_DATA_FOLDER`, `SKIVE_DATA_DIR`, `DOTNET_BUNDLE_EXTRACT_BASE_DIR`, `TEMP`, and `TMP`.
   This keeps all runs in an unauthenticated cold-idle state, blocks cross-run cache reuse, and prevents applications from reading live host credentials.
3. **Warmup window (`15 s` at `500 ms` polling):** The executable starts from its staged directory with `UseShellExecute = $false`. During warmup, the harness records the maximum `TotalProcessorTime` observed per PID (`warmupCpuMax`) so short-lived child processes that exit before second `15` are still counted in `startup_cpu_ms`.
4. **Skive collapsed & expanded verification (`skive-collapsed`, `skive-expanded`):** Skive `v0.4.0` launches settled in compact collapsed mode (`182×30 px` at 96 DPI). Around `3.5 s` after launch, the harness locates `SkiveWindowClass` for the target root PID and verifies state: `skive-collapsed` sends `VK_ESCAPE` (`0x1B`) and confirms compact size (`182x30->182x30`), while `skive-expanded` posts `WM_APP_WAKE_EXPAND` (`0x800C`) and confirms expanded deck size (`182x30->412x598`).
5. **Steady-state sampling (`60 s` at `500 ms` polling):** At the `15 s` mark, the harness records per-PID CPU baselines (`cpuBaseline`). Over the following `60 s`, `Sample-ProcessTree` polls memory, thread, handle, and CPU counters at `500 ms` cadence.
6. **Teardown:** After the `60 s` window, every tracked PID in the target process tree is terminated via `Stop-Process -Force`, followed by a `2 s` cooldown and recursive deletion of the run profile directory.

## Baseline Merging Disclosure (`-TargetIds` + `-MergeExisting`)

When re-benchmarking a new Skive release on the identical hardware rig (`Windows 11 Pro Build 26200`, `AMD Ryzen 7 9700X`, `31.1 GB RAM`), [`bench-windows.ps1`](./bench-windows.ps1) supports targeting only `skive-collapsed` and `skive-expanded` and merging those fresh measurements with the previously verified competitor rows in [`results-windows-x64.json`](./results-windows-x64.json):

- Competitor binary versions, SHA-256 digests, download sizes, installed sizes, and per-run raw telemetry from the baseline run (`2026-12-09T16:06:51Z`) are preserved unmodified without extrapolation.
- Superseded `brim-collapsed` / `brim-expanded` rows are replaced by `skive-collapsed` / `skive-expanded`, each stamped with `measured_at_utc`.
- The output metadata records `methodology.baseline_merged_from_utc` alongside `methodology.skive_measured_at_utc` so readers can inspect exact provenance for every row.

## Recursive Process-Tree Accounting

Measuring only the initial root PID undercounts multi-process shells such as Tauri 2 / WebView2 (`msedgewebview2.exe` GPU, network, storage, and renderer processes). At every `500 ms` sample, `Get-TrackedProcessIds` builds the full target tree:

- **Harness exclusion (`Get-RunnerAncestorPids`):** Walks up to `24` `ParentProcessId` links from the PowerShell runner `$PID` so the runner, terminal, and host environment are never attributed to a target.
- **Seed discovery:** Matches `RootPid`, any running process whose `ExecutablePath` begins with the target's staged `$AppDir`, and any process whose `CommandLine` contains the run-unique `$ProfileMarker` (catching detached WebView2 helper processes spawned under `WEBVIEW2_USER_DATA_FOLDER`).
- **Recursive descendant closure:** Performs breadth-first traversal over `Win32_Process.ParentProcessId` from all seed PIDs to capture every child and grandchild process.

## Metric Definitions and Formulas

Byte values from Windows CIM counters are converted to MiB (`bytes / 1,048,576`) during sampling and rounded to `3` decimal places in summary statistics (`2` decimal places for download and installed MiB).

- **Private Working Set (`priv_ws_mb`):** Sum of `Win32_PerfRawData_PerfProc_Process.WorkingSetPrivate` across the tracked tree. Resident physical pages private to those processes (excluding shared system DLL pages).
- **Private Commit (`priv_commit_mb`):** Sum of `Win32_PerfRawData_PerfProc_Process.PrivateBytes` across the tracked tree. Committed virtual memory backed by physical RAM or the pagefile.
- **Total Working Set (`total_ws_mb`):** Sum of `Win32_PerfRawData_PerfProc_Process.WorkingSet` across the tracked tree (includes shared system DLL mappings).
- **Threads and Handles:** Sum of `ThreadCount` and `HandleCount` across all PIDs in the tracked tree at each sample.
- **Startup CPU (`startup_cpu_ms`):** Sum of `warmupCpuMax[pid]` across all PIDs observed during the `15 s` warmup and at the `t = 15 s` baseline snapshot.
- **Steady-State Idle CPU (`idle_cpu_pct`):**

  ```text
  steadyDeltaCpuMs = sum_k max(0, cpuSteadyMax[k] - cpuBaseline[k])
  idle_cpu_pct     = (steadyDeltaCpuMs / (wallMs * logicalCores)) * 100.0
  ```

  With `logicalCores = 16` and `wallMs ~ 60,000 ms`, a single `15.625 ms` Windows kernel timer tick yields `0.0016%`.
- **Percentiles:** `Get-Percentile` sorts pooled samples ascending and linearly interpolates at `rank = (Pct / 100.0) * (N - 1)` for `Pct = 50` (median) and `Pct = 95`.

## Candidate Screening and Exclusions

- **`wojtekmaj/ai-usage` (excluded):** Exited during launch (`-1073741189`) before completing the `15 s` warmup.
- **`ap08960695/ai-usage-tracker` (excluded):** Electron renderer remained deferred inside the unauthenticated headless sandbox.
- **macOS-only utilities (reference only):** `steipete/CodexBar` (`v0.86.0`, `85.69 MB`), `robinebers/openusage` (`v0.8.1`, `19.25 MB`), `hamed-elfayome/Claude-Usage-Tracker` (`v3.4.0`, `8.93 MB`), and `burakgon/ai-usage-menubar` (`v0.6.0`, `4.45 MB`) do not run on Windows x64 and appear only as published package sizes.

## Verified Competitor Baseline Manifest (Preserved on Merge)

| Target | Version | Asset Filename | Download Size | Installed Size (Files) | SHA-256 Digest |
| --- | --- | --- | ---: | ---: | --- |
| [Claude Account Switcher](https://github.com/SnlperStripes/claude-account-switcher/releases/download/v0.7.0/claude-account-switcher-windows-amd64.exe) | `v0.7.0` | `claude-account-switcher-windows-amd64.exe` | `8,079,872 B` (`7.71 MB`) | `8,079,872 B` (`7.71 MB`, `1`) | `890931971c6f13ae520a14419531173736a1edc861bbd42d7a8291ac26f71bee` |
| [Quota Usage Monitor](https://github.com/rozsazoltan/quota-usage-monitor/releases/download/v2026.10.2/quota-usage.exe) | `v2026.10.2` | `quota-usage.exe` | `25,703,424 B` (`24.51 MB`) | `25,703,424 B` (`24.51 MB`, `1`) | `e93911e49f80b02d7f1e4a64eaace8c82dd1c00f05498b281f86d49d658562ca` |
| [CodexBar for Windows](https://github.com/dontcallmejames/CodexBar-Windows/releases/download/v0.25.8/CodexBar-Windows-0.25.8-win-x64.zip) | `v0.25.8` | `CodexBar-Windows-0.25.8-win-x64.zip` | `69,232,503 B` (`66.03 MB`) | `175,521,035 B` (`167.39 MB`, `459`) | `d296f2597c9a800f4d71350605d2ba67d6e92526a51646bf3f1bea71a1c11e00` |
| [Costats](https://github.com/fmdz387/costats/releases/download/v1.4.6/costats-win-x64-v1.4.6.zip) | `v1.4.6` | `costats-win-x64-v1.4.6.zip` | `60,709,163 B` (`57.90 MB`) | `66,428,575 B` (`63.35 MB`, `4`) | `c2e3f887a25a8f5693ad39eeb0d1b3f359dbcb10075a0d1b12bf097b7df83f92` |
| [Win-CodexBar](https://github.com/nesszer/Win-CodexBar/releases/download/v0.70.0/CodexBar-0.70.0-portable.exe) | `v0.70.0` | `CodexBar-0.70.0-portable.exe` | `41,027,584 B` (`39.13 MB`) | `41,028,507 B` (`39.13 MB`, `23`) | `6607fa34a68b1aea0bbcf810871a71debca628e95df1c8068a14b45510c54454` |

`Skive-Windows-x64.zip` (`987,946 B` / `0.94 MB`, installed `1,931,200 B` / `1.84 MB` across `5` files, SHA-256 `06d86df638501d3c3e4fe8ade7c3828dff587081290585e768954c7a909844da`) was measured fresh for both `skive-collapsed` (`0.789 MB` Priv WS, `3.176 MB` Commit, `62.5 ms` Startup CPU) and `skive-expanded` (`2.336 MB` Priv WS, `4.602 MB` Commit, `171.9 ms` Startup CPU) on `2026-12-23T04:00:07Z`.

## Reproducing Locally

Run all targets from scratch:

```powershell
.\benchmarks\bench-windows.ps1 -FetchMissing -CleanupSandbox
```

Re-measure only Skive and merge cleanly with the preserved competitor baseline:

```powershell
.\benchmarks\bench-windows.ps1 -TargetIds skive-collapsed,skive-expanded -MergeExisting -CleanupSandbox
```

| Parameter | Default | Purpose |
| --- | --- | --- |
| `-TargetIds` | `@()` (all) | Comma-separated or array of target slugs to execute |
| `-MergeExisting` | `$false` | Merge newly measured targets into existing `-OutJson` while preserving competitor rows |
| `-Runs` | `3` | Number of cold-idle runs per target |
| `-WarmupSec` | `15` | Warmup duration before baseline capture |
| `-SampleSec` | `60` | Steady-state sampling duration per run |
| `-IntervalMs` | `500` | Polling cadence in milliseconds |
| `-SandboxRoot` | `%TEMP%\skive-bench-sandbox` | Override staging and isolated profile directory |
| `-OutJson` | `.\benchmarks\results-windows-x64.json` | Output JSON destination |
| `-FetchMissing` | `$false` | Download missing release assets |
| `-CleanupSandbox` | `$false` | Delete `$SandboxRoot` after completion |

## Related Links

- Summary charts: [`README.md` (`#hardware-benchmarks`)](../README.md#hardware-benchmarks)
- Raw telemetry snapshot: [`results-windows-x64.json`](./results-windows-x64.json)
- Project site and docs: [skive-app.pages.dev](https://skive-app.pages.dev) · [skive-app.pages.dev/docs](https://skive-app.pages.dev/docs)
