# Windows x64 Benchmark Methodology

This document records the measurement setup, telemetry definitions, candidate screening, and baseline-merging rules behind [`results-windows-x64.json`](./results-windows-x64.json) (schema version `1`).

All measurements come from [`bench-windows.ps1`](./bench-windows.ps1) running against the targets declared in [`bench-targets.json`](./bench-targets.json).

> **Technical Report (PDF) · `SKV-TR-2026-04`**
>
> Printable US Letter, monochrome Times New Roman edition:
> - Repository copy: [`Skive-v0.4.0-Benchmark-Methodology.pdf`](./Skive-v0.4.0-Benchmark-Methodology.pdf)
> - Hosted copy: [skive-app.pages.dev/benchmarks/Skive-v0.4.0-Benchmark-Methodology.pdf](https://skive-app.pages.dev/benchmarks/Skive-v0.4.0-Benchmark-Methodology.pdf)
>
> Rebuild and verify the PDF locally:
>
> ```powershell
> python .\benchmarks\build_methodology_pdf.py --verify
> ```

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

## macOS Apple Silicon Empirical Study (`bench-macos.sh`)

Windows and macOS use different kernel memory accounting models (`WorkingSetPrivate` / `PrivateBytes` vs. Mach `ri_phys_footprint` / compressed memory). Results from the two platforms are always reported separately with no cross-OS extrapolation.

All six macOS targets were measured on an identical GitHub-hosted Apple Silicon runner (`macOS 26.7.3`, Build `25G342`, `arm64`, `Apple M1 (Virtual)`, `3` physical / `3` logical cores, `7.0 GB` RAM, `Aqua` session) via `libproc_rusage_v2` and saved to [`results-macos-arm64.json`](./results-macos-arm64.json):

- **Skive rows** (`skive-macos-collapsed`, `skive-macos-expanded`): GitHub Actions run `51257225216` (`2026-12-23T05:38:15Z`), after applying the 2-step `PROC_PIDLISTFDS` buffer query (`8` exact open FDs).
- **Competitor rows** (`ai-usage-menubar`, `openusage`, `claude-usage-tracker`, `codexbar-macos`): GitHub Actions run `51251964522` (`2026-12-23T05:10:02Z`), captured prior to that patch when passing `buffer=NULL` returned XNU's table allocation hint (`fd_nfiles + 20 = 45` slots). Peer rows carry `fd_exact: false` in JSON and are not compared on FD count against Skive.

### Measured macOS Summary (`3 × 60 s @ 500 ms`)

| App | Stack (Detected) | Providers | Phys. Footprint (Med / P95) | RSS (Med) | Idle CPU | Startup CPU | P / T | Archive / Bundle (Files) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Skive (Collapsed Idle)** `v0.4.0` | `SwiftUI + AppKit NSPanel + skive-cli` | `15` | **`14.346 MB`** (`14.830`) | **`47.109 MB`** | `0.005%` | `522.7 ms` | `1 / 4` | **`1.82 MB / 4.30 MB`** (`21`) |
| **Skive (Expanded Active)** `v0.4.0` | `SwiftUI + AppKit NSPanel + skive-cli` | `15` | **`21.268 MB`** (`21.330`) | **`63.281 MB`** | `0.035%` | `762.1 ms` | `1 / 5` | **`1.82 MB / 4.30 MB`** (`21`) |
| [AI Usage Menubar](https://github.com/burakgon/ai-usage-menubar/releases/tag/v0.7.0) `v0.7.0` | `SwiftUI + AppKit + Sparkle` | Multi | `15.189 MB` (`34.940`) | `75.703 MB` | `0.005%` | `611.6 ms` | `1 / 3` | `4.65 MB / 12.35 MB` (`62`) |
| [OpenUsage](https://github.com/robinebers/openusage/releases/tag/v0.8.2) `v0.8.2` | `SwiftUI + AppKit + Sparkle` | Multi | `20.987 MB` (`23.799`) | `103.578 MB` | **`0.003%`** | **`514.0 ms`** | `1 / 5` | `19.88 MB / 54.85 MB` (`125`) |
| [Claude Usage Tracker](https://github.com/hamed-elfayome/Claude-Usage-Tracker/releases/tag/v3.5.0) `v3.5.0` | `SwiftUI + AppKit + Sparkle` | `1 (Claude)` | `23.049 MB` (`23.815`) | `89.531 MB` | `0.025%` | `676.2 ms` | `1 / 4` | `10.72 MB / 45.59 MB` (`98`) |
| [CodexBar](https://github.com/steipete/CodexBar/releases/tag/v0.88.1) `v0.88.1` | `SwiftUI + AppKit + Sparkle` | Multi | `23.830 MB` (`26.580`) | `101.078 MB` | `0.005%` | `805.4 ms` | `1 / 3` | `84.53 MB / 202.80 MB` (`1,106`) |

### Verified macOS Artifact Manifest

| Target | Version | Asset Filename | Archive Size | Bundle Size (Files) | SHA-256 Digest |
| --- | --- | --- | ---: | ---: | --- |
| Skive (local build) | `v0.4.0` | `Skive-macOS-local.zip` | `1,910,214 B` (`1.82 MB`) | `4,511,206 B` (`4.30 MB`, `21`) | `fcf3bb2ad819443596cabac9574755d7ae469514717e12dc453d6269b3531f2b` |
| AI Usage Menubar | `v0.7.0` | `AI-Usage.dmg` | `4,877,668 B` (`4.65 MB`) | `12,947,825 B` (`12.35 MB`, `62`) | `69e2e6c8ff37ce56d44652b802badf75e192b7c2286d8355b53f13eb4b3feb45` |
| OpenUsage | `v0.8.2` | `OpenUsage-0.8.2.dmg` | `20,848,173 B` (`19.88 MB`) | `57,518,688 B` (`54.85 MB`, `125`) | `8992f3033bd542b5554898d9eae02b31e40bdc72c59cd093a885df2b41f1e3d6` |
| Claude Usage Tracker | `v3.5.0` | `Claude-Usage.zip` | `11,241,797 B` (`10.72 MB`) | `47,803,327 B` (`45.59 MB`, `98`) | `14ce3e84d7bf0133c934cc82ae781d8df6b4a49cbec487646391c08a7d40ed5c` |
| CodexBar | `v0.88.1` | `CodexBar-macos-universal-0.88.1.zip` | `88,634,708 B` (`84.53 MB`) | `212,651,861 B` (`202.80 MB`, `1,106`) | `7a9db5258f910e0b0be10cf979e13342a8acad5243c857cdf6756ebe3f2b18cc` |

### Kernel Metrics (Recursive Process Tree)

Every `500 ms` poll walks the full target descendant tree (excluding up to `24` runner ancestor PIDs) and queries Darwin `libSystem.B.dylib` (`libproc` / Mach) counters:

- **Physical Footprint (`ri_phys_footprint`):** Returned by `proc_pid_rusage(pid, RUSAGE_INFO_V2, ...)`. Matches Activity Monitor's Memory column (dirty, compressed, and kernel-charged bytes).
- **Resident Size (`ri_resident_size`):** Returned by `proc_pid_rusage(pid, RUSAGE_INFO_V2, ...)` as RSS bytes.
- **CPU Time (`ri_user_time + ri_system_time`):** Converted from Mach absolute ticks to milliseconds via `mach_timebase_info` (`numer / denom / 1,000,000`), aggregated for `startup_cpu_ms` (warmup max) and `idle_cpu_pct` (steady-state delta divided by `wall_ms * logical_cores`).
- **Threads (`pti_threadnum`):** Read from `proc_pidinfo(pid, PROC_PIDTASKINFO, ...)`.
- **Open File Descriptors (2-step query):** Queries buffer size via `proc_pidinfo(pid, PROC_PIDLISTFDS, 0, None, 0)`, allocates a buffer of that size, and calls `proc_pidinfo` again to count `actual_bytes // 8` (`sizeof(struct proc_fdinfo)`).
- **Fallback:** If `proc_pid_rusage` rejects a PID, the sampler falls back to `ps -o rss=,time=` and tags the sample method `ps_fallback`.

### Sandbox Isolation

Each trial creates a unique empty profile directory (`bench-<slug>-r<run>-<rand>`) with subdirectories `tmp`, `config`, `data`, `cache`, and `skive`, and assigns isolated environment variables:

- `HOME`, `CFFIXED_USER_HOME` → `<profile>`
- `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` → `<profile>/config`, `<profile>/data`, `<profile>/cache`
- `SKIVE_DATA_DIR` → `<profile>/skive`
- `TMPDIR` → `<profile>/tmp`
- `SKIVE_BENCH_NO_PROMPTS=1` (suppresses interactive first-run prompts)
- `SKIVE_BENCH_EXPAND=1` (set only for `skive-macos-expanded`; unset for all other targets)

### Running on macOS

```bash
chmod +x ./benchmarks/bench-macos.sh
./benchmarks/bench-macos.sh --fetch-missing --cleanup-sandbox
```

Supported flags: `--config <path>`, `--out <path>`, `--sandbox <dir>`, `--runs <n>`, `--warmup <sec>`, `--sample <sec>`, `--interval-ms <ms>`, `--targets <csv>`, `--skive-app <path>`, `--fetch-missing`, `--cleanup-sandbox`.

## Related Links

- Technical Report (PDF): [`Skive-v0.4.0-Benchmark-Methodology.pdf`](./Skive-v0.4.0-Benchmark-Methodology.pdf) · [hosted copy](https://skive-app.pages.dev/benchmarks/Skive-v0.4.0-Benchmark-Methodology.pdf)
- Summary charts: [`README.md` (`#hardware-benchmarks`)](../README.md#hardware-benchmarks)
- Raw telemetry snapshots: [`results-windows-x64.json`](./results-windows-x64.json) · [`results-macos-arm64.json`](./results-macos-arm64.json)
- macOS harness & manifest: [`bench-macos.sh`](./bench-macos.sh) · [`bench-targets-macos.json`](./bench-targets-macos.json)
- Project site and docs: [skive-app.pages.dev](https://skive-app.pages.dev) · [skive-app.pages.dev/docs](https://skive-app.pages.dev/docs)
