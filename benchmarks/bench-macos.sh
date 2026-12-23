#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

CONFIG_PATH="$SCRIPT_DIR/bench-targets-macos.json"
OUT_JSON="$SCRIPT_DIR/results-macos-arm64.json"
SANDBOX_ROOT="${TMPDIR:-/tmp}/skive-bench-macos"
RUNS=3
WARMUP_SEC=15
SAMPLE_SEC=60
INTERVAL_MS=500
FETCH_MISSING=0
CLEANUP_SANDBOX=0
TARGETS_FILTER=""
SKIVE_APP_OVERRIDE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --config) CONFIG_PATH="$2"; shift 2 ;;
    --out) OUT_JSON="$2"; shift 2 ;;
    --sandbox) SANDBOX_ROOT="$2"; shift 2 ;;
    --runs) RUNS="$2"; shift 2 ;;
    --warmup) WARMUP_SEC="$2"; shift 2 ;;
    --sample) SAMPLE_SEC="$2"; shift 2 ;;
    --interval-ms) INTERVAL_MS="$2"; shift 2 ;;
    --targets) TARGETS_FILTER="$2"; shift 2 ;;
    --skive-app) SKIVE_APP_OVERRIDE="$2"; shift 2 ;;
    --fetch-missing) FETCH_MISSING=1; shift ;;
    --cleanup-sandbox) CLEANUP_SANDBOX=1; shift ;;
    -h|--help)
      cat <<'EOF'
Usage: benchmarks/bench-macos.sh [options]

Runs cold-idle hardware benchmarks on macOS using Mach/libproc counters:
  ri_phys_footprint (Activity Monitor Memory), ri_resident_size (RSS),
  ri_user_time + ri_system_time (Mach CPU ns), PROC_PIDTASKINFO threads,
  and PROC_PIDLISTFDS open file descriptors across the full recursive process tree.

Options:
  --config <path>       Target manifest JSON (default: benchmarks/bench-targets-macos.json)
  --out <path>          Output JSON path (default: benchmarks/results-macos-arm64.json)
  --sandbox <dir>       Staging and isolated profile root (default: $TMPDIR/skive-bench-macos)
  --runs <n>            Cold-idle runs per target (default: 3)
  --warmup <sec>        Warmup duration before steady-state baseline (default: 15)
  --sample <sec>        Steady-state sampling duration (default: 60)
  --interval-ms <ms>    Sampling cadence in ms (default: 500)
  --targets <csv>       Comma-separated target slugs to run
  --skive-app <path>    Reuse an existing built Skive.app bundle
  --fetch-missing       Download missing competitor DMG/ZIP assets
  --cleanup-sandbox     Delete sandbox root after completion
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: bench-macos.sh must run on macOS (Darwin)." >&2
  exit 1
fi

export SKIVE_REPO_ROOT="$REPO_ROOT"
export SKIVE_CONFIG_PATH="$CONFIG_PATH"
export SKIVE_OUT_JSON="$OUT_JSON"
export SKIVE_SANDBOX_ROOT="$SANDBOX_ROOT"
export SKIVE_RUNS="$RUNS"
export SKIVE_WARMUP_SEC="$WARMUP_SEC"
export SKIVE_SAMPLE_SEC="$SAMPLE_SEC"
export SKIVE_INTERVAL_MS="$INTERVAL_MS"
export SKIVE_FETCH_MISSING="$FETCH_MISSING"
export SKIVE_CLEANUP_SANDBOX="$CLEANUP_SANDBOX"
export SKIVE_TARGETS_FILTER="$TARGETS_FILTER"
export SKIVE_APP_OVERRIDE="$SKIVE_APP_OVERRIDE"

python3 - <<'PY'
import ctypes
import datetime
import hashlib
import json
import math
import os
import plistlib
import random
import shutil
import signal
import string
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO_ROOT = Path(os.environ["SKIVE_REPO_ROOT"])
CONFIG_PATH = Path(os.environ["SKIVE_CONFIG_PATH"])
OUT_JSON = Path(os.environ["SKIVE_OUT_JSON"])
SANDBOX_ROOT = Path(os.environ["SKIVE_SANDBOX_ROOT"])
RUNS = int(os.environ["SKIVE_RUNS"])
WARMUP_SEC = int(os.environ["SKIVE_WARMUP_SEC"])
SAMPLE_SEC = int(os.environ["SKIVE_SAMPLE_SEC"])
INTERVAL_MS = int(os.environ["SKIVE_INTERVAL_MS"])
FETCH_MISSING = os.environ["SKIVE_FETCH_MISSING"] == "1"
CLEANUP_SANDBOX = os.environ["SKIVE_CLEANUP_SANDBOX"] == "1"
TARGETS_FILTER = os.environ["SKIVE_TARGETS_FILTER"].strip()
SKIVE_APP_OVERRIDE = os.environ["SKIVE_APP_OVERRIDE"].strip()

MIB = 1048576.0

# ---------------------------------------------------------------------------
# Mach / libproc ctypes bindings
# ---------------------------------------------------------------------------
libsystem = ctypes.CDLL("/usr/lib/libSystem.B.dylib")

class MachTimebaseInfo(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]

_tb = MachTimebaseInfo()
libsystem.mach_timebase_info(ctypes.byref(_tb))
TICK_TO_MS = (float(_tb.numer) / float(_tb.denom)) / 1_000_000.0 if _tb.denom else 1e-6

# Constants from <sys/resource.h> and <sys/proc_info.h>
RUSAGE_INFO_V2 = 2
PROC_PIDTASKINFO = 4
PROC_PIDLISTFDS = 1
PROC_FDINFO_SIZE = 8  # sizeof(struct proc_fdinfo) on Darwin

libsystem.proc_pid_rusage.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_void_p]
libsystem.proc_pid_rusage.restype = ctypes.c_int

libsystem.proc_pidinfo.argtypes = [
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_uint64,
    ctypes.c_void_p,
    ctypes.c_int,
]
libsystem.proc_pidinfo.restype = ctypes.c_int

def sample_pid_libproc(pid: int):
    """Returns dict with phys_footprint_b, rss_b, cpu_ms, threads, fds, method."""
    rusage_buf = ctypes.create_string_buffer(512)
    rc = libsystem.proc_pid_rusage(pid, RUSAGE_INFO_V2, rusage_buf)
    if rc == 0:
        # Layout of rusage_info_v0/v2:
        # 0..15:  ri_uuid[16]
        # 16..87: 9 x uint64 -> user_time, system_time, pkg_idle_wkups,
        #         interrupt_wkups, pageins, wired_size, resident_size,
        #         phys_footprint, proc_start_abstime
        fields = struct.unpack_from("<9Q", rusage_buf.raw, 16)
        user_t, sys_t = fields[0], fields[1]
        rss_b = fields[6]
        phys_b = fields[7]
        cpu_ms = (user_t + sys_t) * TICK_TO_MS
        method = "libproc_rusage_v2"
    else:
        # Fallback to ps if proc_pid_rusage rejects (e.g. hardened entitlement / race)
        try:
            out = subprocess.check_output(
                ["ps", "-o", "rss=,time=", "-p", str(pid)],
                stderr=subprocess.DEVNULL,
                text=True,
                timeout=3,
            ).strip()
            if not out:
                return None
            parts = out.split()
            rss_b = int(parts[0]) * 1024
            phys_b = rss_b
            cpu_ms = parse_ps_time_ms(parts[1])
            method = "ps_fallback"
        except Exception:
            return None

    threads = 0
    task_buf = ctypes.create_string_buffer(256)
    t_ret = libsystem.proc_pidinfo(pid, PROC_PIDTASKINFO, 0, task_buf, 256)
    if t_ret >= 96:
        # pti_threadnum is int32 at offset 84 in struct proc_taskinfo
        threads = max(0, struct.unpack_from("<i", task_buf.raw, 84)[0])

    fds = 0
    fd_needed = libsystem.proc_pidinfo(pid, PROC_PIDLISTFDS, 0, None, 0)
    if fd_needed > 0:
        fd_buf = ctypes.create_string_buffer(fd_needed)
        fd_actual = libsystem.proc_pidinfo(pid, PROC_PIDLISTFDS, 0, fd_buf, fd_needed)
        if fd_actual > 0:
            fds = fd_actual // PROC_FDINFO_SIZE

    return {
        "phys_footprint_b": phys_b,
        "rss_b": rss_b,
        "cpu_ms": cpu_ms,
        "threads": threads,
        "fds": fds,
        "method": method,
    }

def parse_ps_time_ms(s: str) -> float:
    # Formats: MM:SS.hh, HH:MM:SS, D-HH:MM:SS
    days = 0
    if "-" in s:
        d_str, s = s.split("-", 1)
        days = int(d_str)
    parts = [float(p) for p in s.split(":")]
    if len(parts) == 3:
        sec = parts[0] * 3600 + parts[1] * 60 + parts[2]
    elif len(parts) == 2:
        sec = parts[0] * 60 + parts[1]
    else:
        sec = parts[0]
    return (days * 86400 + sec) * 1000.0

def run_cmd_out(cmd):
    try:
        return subprocess.check_output(cmd, stderr=subprocess.DEVNULL, text=True, timeout=15).strip()
    except Exception:
        return ""

def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()

def dir_stats(root: Path):
    total_bytes = 0
    file_count = 0
    for dirpath, _, filenames in os.walk(root):
        for fn in filenames:
            p = Path(dirpath) / fn
            try:
                if not p.is_symlink():
                    total_bytes += p.stat().st_size
                    file_count += 1
            except OSError:
                pass
    return total_bytes, file_count

def percentile(values, pct: float) -> float:
    if not values:
        return 0.0
    s = sorted(values)
    if len(s) == 1:
        return float(s[0])
    rank = (pct / 100.0) * (len(s) - 1)
    lo = int(math.floor(rank))
    hi = min(lo + 1, len(s) - 1)
    frac = rank - lo
    return float(s[lo] + (s[hi] - s[lo]) * frac)

def stats_obj(values, decimals=3):
    if not values:
        return {"min": 0.0, "median": 0.0, "p95": 0.0, "max": 0.0}
    return {
        "min": round(min(values), decimals),
        "median": round(percentile(values, 50.0), decimals),
        "p95": round(percentile(values, 95.0), decimals),
        "max": round(max(values), decimals),
    }

def detect_runner_ancestors():
    ancestors = set()
    cur = os.getpid()
    for _ in range(24):
        if cur <= 1 or cur in ancestors:
            break
        ancestors.add(cur)
        out = run_cmd_out(["ps", "-o", "ppid=", "-p", str(cur)])
        try:
            cur = int(out.strip())
        except ValueError:
            break
    return ancestors

RUNNER_ANCESTORS = detect_runner_ancestors()

def get_process_table():
    procs = {}
    try:
        out = subprocess.check_output(
            ["ps", "-axo", "pid=,ppid=,command="],
            stderr=subprocess.DEVNULL,
            text=True,
            timeout=5,
        )
        for line in out.splitlines():
            parts = line.strip().split(None, 2)
            if len(parts) < 2:
                continue
            try:
                pid = int(parts[0])
                ppid = int(parts[1])
            except ValueError:
                continue
            cmd = parts[2] if len(parts) >= 3 else ""
            procs[pid] = (ppid, cmd)
    except Exception:
        pass
    return procs

def get_tracked_pids(root_pid: int, app_bundle_str: str, profile_marker: str):
    procs = get_process_table()
    children_map = {}
    seeds = set()
    for pid, (ppid, cmd) in procs.items():
        children_map.setdefault(ppid, []).append(pid)
        if pid in RUNNER_ANCESTORS:
            continue
        if pid == root_pid:
            seeds.add(pid)
        elif app_bundle_str and app_bundle_str in cmd:
            seeds.add(pid)
        elif profile_marker and profile_marker in cmd:
            seeds.add(pid)

    visited = set()
    queue = list(seeds)
    while queue:
        p = queue.pop(0)
        if p in visited or p in RUNNER_ANCESTORS:
            continue
        if p in procs:
            visited.add(p)
            for child in children_map.get(p, []):
                if child not in visited and child not in RUNNER_ANCESTORS:
                    queue.append(child)
    return sorted(visited)

def sample_tree(root_pid: int, app_bundle_str: str, profile_marker: str):
    pids = get_tracked_pids(root_pid, app_bundle_str, profile_marker)
    phys_b = 0
    rss_b = 0
    threads = 0
    fds = 0
    per_pid_cpu = {}
    methods = set()
    alive_pids = 0
    for pid in pids:
        info = sample_pid_libproc(pid)
        if info is None:
            continue
        alive_pids += 1
        phys_b += info["phys_footprint_b"]
        rss_b += info["rss_b"]
        threads += info["threads"]
        fds += info["fds"]
        per_pid_cpu[pid] = info["cpu_ms"]
        methods.add(info["method"])
    return {
        "procs": alive_pids,
        "phys_mb": phys_b / MIB,
        "rss_mb": rss_b / MIB,
        "threads": threads,
        "fds": fds,
        "per_pid_cpu": per_pid_cpu,
        "methods": methods,
    }

def detect_bundle_meta(app_bundle: Path, declared_stack: str):
    plist_path = app_bundle / "Contents" / "Info.plist"
    bundle_exec = ""
    bundle_ver = ""
    bundle_id = ""
    if plist_path.is_file():
        with plist_path.open("rb") as f:
            pl = plistlib.load(f)
        bundle_exec = str(pl.get("CFBundleExecutable", ""))
        bundle_ver = str(pl.get("CFBundleShortVersionString", ""))
        bundle_id = str(pl.get("CFBundleIdentifier", ""))

    # Verify runtime frameworks inside bundle to avoid guessed stack labels
    fw_dir = app_bundle / "Contents" / "Frameworks"
    fw_names = []
    if fw_dir.is_dir():
        fw_names = [p.name for p in fw_dir.iterdir()]

    exec_path = app_bundle / "Contents" / "MacOS" / bundle_exec if bundle_exec else None
    otool_out = run_cmd_out(["otool", "-L", str(exec_path)]) if exec_path and exec_path.is_file() else ""
    detected_stack = declared_stack
    if any("Electron" in n for n in fw_names):
        detected_stack = "Electron"
    elif "WebKit.framework" in otool_out and "SwiftUI.framework" not in otool_out:
        detected_stack = "WebKit Hybrid"
    elif "SwiftUI.framework" in otool_out and "AppKit.framework" in otool_out:
        if any("Sparkle" in n for n in fw_names) and "Sparkle" not in detected_stack:
            detected_stack = "SwiftUI + AppKit + Sparkle"
    return {
        "executable": bundle_exec,
        "bundle_version": bundle_ver,
        "bundle_id": bundle_id,
        "frameworks": sorted(fw_names),
        "stack": detected_stack,
    }

def find_app_bundle(root: Path):
    # Shallowest .app bundle outside __MACOSX
    candidates = []
    for p in root.rglob("*.app"):
        if "__MACOSX" in p.parts:
            continue
        if (p / "Contents" / "Info.plist").is_file():
            candidates.append(p)
    if not candidates:
        return None
    candidates.sort(key=lambda x: len(x.parts))
    return candidates[0]

def stage_target(target, dl_dir: Path, apps_dir: Path):
    slug = target["slug"]
    app_dir = apps_dir / target.get("app_dir_name", slug)
    if target.get("build_local"):
        skive_stage = apps_dir / "skive-local"
        built_app = Path(SKIVE_APP_OVERRIDE) if SKIVE_APP_OVERRIDE else (skive_stage / "Skive.app")
        if not built_app.is_dir():
            skive_stage.mkdir(parents=True, exist_ok=True)
            print(f"==> Building local Skive.app via scripts/install-macos.sh -> {skive_stage}", flush=True)
            subprocess.check_call(
                [
                    "bash",
                    str(REPO_ROOT / "scripts" / "install-macos.sh"),
                    "--prefix",
                    str(skive_stage),
                    "--no-launch",
                    "--skip-cli-symlink",
                ],
                cwd=str(REPO_ROOT),
            )
            built_app = skive_stage / "Skive.app"
        archive_path = dl_dir / "Skive-macOS-local.zip"
        if not archive_path.is_file():
            subprocess.check_call(
                ["ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", str(built_app), str(archive_path)]
            )
        dl_bytes = archive_path.stat().st_size
        dl_sha = sha256_file(archive_path)
        inst_bytes, file_count = dir_stats(built_app)
        return {
            "app_bundle": built_app,
            "filename": archive_path.name,
            "url": f"https://github.com/Gariqz/skive/releases/tag/{target['version']}",
            "sha256": dl_sha,
            "download_bytes": dl_bytes,
            "installed_bytes": inst_bytes,
            "file_count": file_count,
        }

    asset_name = target["download_asset"]
    asset_url = target["download_url"]
    asset_path = dl_dir / asset_name
    if not asset_path.is_file():
        if not FETCH_MISSING:
            raise FileNotFoundError(f"Asset missing and --fetch-missing not set: {asset_path}")
        print(f"==> Downloading {asset_name} ...", flush=True)
        subprocess.check_call(["curl", "-fSL", "--retry", "3", "-o", str(asset_path), asset_url])

    dl_bytes = asset_path.stat().st_size
    dl_sha = sha256_file(asset_path)

    existing_app = find_app_bundle(app_dir) if app_dir.is_dir() else None
    if existing_app is None:
        if app_dir.exists():
            shutil.rmtree(app_dir)
        app_dir.mkdir(parents=True, exist_ok=True)
        lower = asset_name.lower()
        if lower.endswith(".zip"):
            subprocess.check_call(["ditto", "-x", "-k", str(asset_path), str(app_dir)])
        elif lower.endswith(".dmg"):
            mnt = Path(tempfile.mkdtemp(prefix=f"skive-mnt-{slug}-"))
            try:
                subprocess.check_call(
                    [
                        "hdiutil",
                        "attach",
                        str(asset_path),
                        "-nobrowse",
                        "-readonly",
                        "-noverify",
                        "-mountpoint",
                        str(mnt),
                    ],
                    stdout=subprocess.DEVNULL,
                )
                dmg_app = find_app_bundle(mnt)
                if dmg_app is None:
                    raise RuntimeError(f"No .app bundle found inside DMG: {asset_name}")
                subprocess.check_call(["ditto", str(dmg_app), str(app_dir / dmg_app.name)])
            finally:
                subprocess.call(["hdiutil", "detach", str(mnt), "-force"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                shutil.rmtree(mnt, ignore_errors=True)
        else:
            raise RuntimeError(f"Unsupported archive format: {asset_name}")
        existing_app = find_app_bundle(app_dir)
        if existing_app is None:
            raise RuntimeError(f"Failed to locate extracted .app for {slug}")

    subprocess.call(["xattr", "-dr", "com.apple.quarantine", str(existing_app)], stderr=subprocess.DEVNULL)
    inst_bytes, file_count = dir_stats(existing_app)
    return {
        "app_bundle": existing_app,
        "filename": asset_name,
        "url": asset_url,
        "sha256": dl_sha,
        "download_bytes": dl_bytes,
        "installed_bytes": inst_bytes,
        "file_count": file_count,
    }

def terminate_pids(pids):
    for pid in pids:
        try:
            os.kill(pid, signal.SIGTERM)
        except OSError:
            pass
    time.sleep(0.5)
    for pid in pids:
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            pass

def main():
    cfg = json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
    targets = cfg["targets"]
    if TARGETS_FILTER:
        wanted = {s.strip().lower() for s in TARGETS_FILTER.split(",") if s.strip()}
        targets = [t for t in targets if t["slug"].lower() in wanted]
        if not targets:
            raise SystemExit(f"No matching targets for --targets={TARGETS_FILTER}")

    dl_dir = SANDBOX_ROOT / "downloads"
    apps_dir = SANDBOX_ROOT / "apps"
    profiles_dir = SANDBOX_ROOT / "profiles"
    for d in (dl_dir, apps_dir, profiles_dir):
        d.mkdir(parents=True, exist_ok=True)

    sw_product = run_cmd_out(["sw_vers", "-productName"]) or "macOS"
    sw_ver = run_cmd_out(["sw_vers", "-productVersion"])
    sw_build = run_cmd_out(["sw_vers", "-buildVersion"])
    arch = run_cmd_out(["uname", "-m"])
    cpu_brand = run_cmd_out(["sysctl", "-n", "machdep.cpu.brand_string"]) or f"Apple Silicon ({arch})"
    phys_cores = int(run_cmd_out(["sysctl", "-n", "hw.physicalcpu"]) or "1")
    logical_cores = int(run_cmd_out(["sysctl", "-n", "hw.logicalcpu"]) or str(phys_cores))
    mem_bytes = int(run_cmd_out(["sysctl", "-n", "hw.memsize"]) or "0")
    ram_gb = round(mem_bytes / (1024 ** 3), 1) if mem_bytes else 0.0
    session_mgr = run_cmd_out(["launchctl", "managername"]) or "unknown"

    print(f"Host: {sw_product} {sw_ver} ({sw_build}) {arch} | {cpu_brand} ({phys_cores}P/{logical_cores}L) | {ram_gb} GB | session={session_mgr}", flush=True)

    results = []
    excluded = []
    now_iso = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    for target in targets:
        slug = target["slug"]
        print(f"\n=== Target: {slug} ({target['version']}) ===", flush=True)
        try:
            staged = stage_target(target, dl_dir, apps_dir)
        except Exception as exc:
            print(f"EXCLUDED {slug}: staging error: {exc}", flush=True)
            excluded.append({
                "slug": slug,
                "name": target["display_name"],
                "repo": target["repo"],
                "version": target["version"],
                "reason": f"Staging failed: {exc}",
            })
            continue

        bundle = staged["app_bundle"]
        meta = detect_bundle_meta(bundle, target["stack"])
        exec_path = bundle / "Contents" / "MacOS" / meta["executable"]
        if not exec_path.is_file():
            reason = f"Missing executable {exec_path}"
            print(f"EXCLUDED {slug}: {reason}", flush=True)
            excluded.append({
                "slug": slug,
                "name": target["display_name"],
                "repo": target["repo"],
                "version": target["version"],
                "reason": reason,
            })
            continue
        os.chmod(exec_path, 0o755)
        print(f"  Bundle: {bundle.name} exec={meta['executable']} ver={meta['bundle_version']} stack={meta['stack']} dl={staged['download_bytes']/MIB:.2f}MB inst={staged['installed_bytes']/MIB:.2f}MB files={staged['file_count']}", flush=True)

        target_runs = []
        all_phys, all_rss, all_cpu, all_startup, all_procs, all_threads, all_fds = [], [], [], [], [], [], []
        all_methods = set()
        failed_reason = None

        for r in range(1, RUNS + 1):
            rand = "".join(random.choices(string.ascii_lowercase + string.digits, k=8))
            marker = f"bench-{slug}-r{r}-{rand}"
            prof = profiles_dir / marker
            for sub in ("tmp", "config", "data", "cache", "skive"):
                (prof / sub).mkdir(parents=True, exist_ok=True)
            stderr_log = prof / "stderr.log"

            env = os.environ.copy()
            env["HOME"] = str(prof)
            env["CFFIXED_USER_HOME"] = str(prof)
            env["XDG_CONFIG_HOME"] = str(prof / "config")
            env["XDG_DATA_HOME"] = str(prof / "data")
            env["XDG_CACHE_HOME"] = str(prof / "cache")
            env["SKIVE_DATA_DIR"] = str(prof / "skive")
            env["TMPDIR"] = str(prof / "tmp")
            env["SKIVE_BENCH_NO_PROMPTS"] = "1"
            if target.get("expand_skive_panel"):
                env["SKIVE_BENCH_EXPAND"] = "1"
            else:
                env.pop("SKIVE_BENCH_EXPAND", None)

            with stderr_log.open("w", encoding="utf-8", errors="replace") as err_f:
                proc = subprocess.Popen(
                    [str(exec_path)],
                    cwd=str(bundle / "Contents" / "MacOS"),
                    env=env,
                    stdout=subprocess.DEVNULL,
                    stderr=err_f,
                    start_new_session=True,
                )

                warmup_cpu_max = {}
                seen_pids = {proc.pid}
                warmup_end = time.monotonic() + WARMUP_SEC
                while time.monotonic() < warmup_end:
                    if proc.poll() is not None:
                        break
                    snap = sample_tree(proc.pid, str(bundle), marker)
                    for p, c_ms in snap["per_pid_cpu"].items():
                        seen_pids.add(p)
                        warmup_cpu_max[p] = max(warmup_cpu_max.get(p, 0.0), c_ms)
                    time.sleep(INTERVAL_MS / 1000.0)

                if proc.poll() is not None:
                    err_tail = ""
                    try:
                        err_tail = stderr_log.read_text(encoding="utf-8", errors="replace").strip()[-400:]
                    except OSError:
                        pass
                    failed_reason = f"Exited during warmup (run {r}, code={proc.returncode}): {err_tail}"
                    terminate_pids(seen_pids | set(get_tracked_pids(proc.pid, str(bundle), marker)))
                    shutil.rmtree(prof, ignore_errors=True)
                    break

                # Steady-state baseline at t = WARMUP_SEC
                base_snap = sample_tree(proc.pid, str(bundle), marker)
                cpu_baseline = {}
                for p, c_ms in base_snap["per_pid_cpu"].items():
                    seen_pids.add(p)
                    warmup_cpu_max[p] = max(warmup_cpu_max.get(p, 0.0), c_ms)
                    cpu_baseline[p] = c_ms
                startup_cpu_ms = sum(warmup_cpu_max.values())

                steady_cpu_max = dict(cpu_baseline)
                r_phys, r_rss, r_procs, r_threads, r_fds = [], [], [], [], []
                t_start = time.monotonic()
                t_end = t_start + SAMPLE_SEC
                while time.monotonic() < t_end:
                    if proc.poll() is not None:
                        break
                    snap = sample_tree(proc.pid, str(bundle), marker)
                    if snap["procs"] == 0:
                        break
                    all_methods.update(snap["methods"])
                    for p, c_ms in snap["per_pid_cpu"].items():
                        seen_pids.add(p)
                        steady_cpu_max[p] = max(steady_cpu_max.get(p, 0.0), c_ms)
                    r_phys.append(snap["phys_mb"])
                    r_rss.append(snap["rss_mb"])
                    r_procs.append(snap["procs"])
                    r_threads.append(snap["threads"])
                    r_fds.append(snap["fds"])
                    time.sleep(INTERVAL_MS / 1000.0)

                wall_ms = (time.monotonic() - t_start) * 1000.0
                steady_delta_cpu_ms = sum(
                    max(0.0, steady_cpu_max[p] - cpu_baseline.get(p, 0.0))
                    for p in steady_cpu_max
                )
                idle_cpu_pct = (
                    (steady_delta_cpu_ms / (wall_ms * logical_cores)) * 100.0
                    if wall_ms > 0 and logical_cores > 0
                    else 0.0
                )

                # Teardown entire tracked tree cleanly
                live_now = get_tracked_pids(proc.pid, str(bundle), marker)
                terminate_pids(seen_pids | set(live_now))
                try:
                    proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    proc.kill()
                time.sleep(2.0)

            shutil.rmtree(prof, ignore_errors=True)

            if not r_phys:
                failed_reason = f"No steady-state samples collected in run {r}"
                break

            print(
                f"  Run {r}/{RUNS}: n={len(r_phys)} phys_med={percentile(r_phys,50):.3f}MB "
                f"rss_med={percentile(r_rss,50):.3f}MB idle_cpu={idle_cpu_pct:.4f}% "
                f"startup={startup_cpu_ms:.1f}ms procs={int(percentile(r_procs,50))} "
                f"thr={int(percentile(r_threads,50))} fds={int(percentile(r_fds,50))}",
                flush=True,
            )

            all_phys.extend(r_phys)
            all_rss.extend(r_rss)
            all_cpu.append(idle_cpu_pct)
            all_startup.append(startup_cpu_ms)
            all_procs.extend(r_procs)
            all_threads.extend(r_threads)
            all_fds.extend(r_fds)

            target_runs.append({
                "run": r,
                "samples": len(r_phys),
                "wall_ms": round(wall_ms, 1),
                "panel_state": "expanded" if target.get("expand_skive_panel") else ("collapsed" if target.get("build_local") else None),
                "startup_cpu_ms": round(startup_cpu_ms, 2),
                "steady_cpu_ms": round(steady_delta_cpu_ms, 2),
                "idle_cpu_pct": round(idle_cpu_pct, 4),
                "phys_footprint_mb": stats_obj(r_phys, 3),
                "rss_mb": stats_obj(r_rss, 3),
                "procs_median": int(round(percentile(r_procs, 50))),
                "procs_max": int(max(r_procs)),
                "threads_median": int(round(percentile(r_threads, 50))),
                "fds_median": int(round(percentile(r_fds, 50))),
            })

        if failed_reason or len(target_runs) == 0:
            print(f"EXCLUDED {slug}: {failed_reason}", flush=True)
            excluded.append({
                "slug": slug,
                "name": target["display_name"],
                "repo": target["repo"],
                "version": target["version"],
                "reason": failed_reason or "No runs completed",
            })
            continue

        results.append({
            "slug": slug,
            "name": target["display_name"],
            "repo": target["repo"],
            "version": target["version"],
            "bundle_version": meta["bundle_version"],
            "stack": meta["stack"],
            "providers_supported": target["providers_supported"],
            "highlight": bool(target.get("highlight", False)),
            "measured_at_utc": now_iso,
            "sampler_methods": sorted(all_methods),
            "artifact": {
                "filename": staged["filename"],
                "url": staged["url"],
                "sha256": staged["sha256"],
                "download_bytes": staged["download_bytes"],
                "download_mb": round(staged["download_bytes"] / MIB, 2),
                "installed_bytes": staged["installed_bytes"],
                "installed_mb": round(staged["installed_bytes"] / MIB, 2),
                "file_count": staged["file_count"],
            },
            "summary": {
                "total_samples": len(all_phys),
                "phys_footprint_mb": stats_obj(all_phys, 3),
                "rss_mb": stats_obj(all_rss, 3),
                "idle_cpu_pct": stats_obj(all_cpu, 3),
                "startup_cpu_ms": stats_obj(all_startup, 3),
                "processes": stats_obj(all_procs, 0),
                "threads": stats_obj(all_threads, 0),
                "fds": stats_obj(all_fds, 0),
            },
            "runs": target_runs,
        })

    output = {
        "schema_version": 1,
        "generated_at_utc": now_iso,
        "methodology": {
            "runs_per_target": RUNS,
            "warmup_seconds": WARMUP_SEC,
            "sample_window_seconds": SAMPLE_SEC,
            "sample_interval_ms": INTERVAL_MS,
            "accounting_scope": "Full recursive POSIX/Mach process tree via libproc proc_pid_rusage(RUSAGE_INFO_V2), PROC_PIDTASKINFO, and PROC_PIDLISTFDS",
            "state_mode": "Unauthenticated cold-idle in isolated HOME/CFFIXED_USER_HOME/XDG_*/SKIVE_DATA_DIR per run with SKIVE_BENCH_NO_PROMPTS=1",
            "skive_panel_trigger": "SKIVE_BENCH_EXPAND=1 opens FloatingPanel after 3.0s splash settle; unset keeps collapsed menu-bar state",
            "session_manager": session_mgr,
        },
        "environment": {
            "os": f"{sw_product} {sw_ver}",
            "os_build": sw_build,
            "arch": arch,
            "cpu": cpu_brand,
            "physical_cores": phys_cores,
            "logical_cores": logical_cores,
            "ram_gb": ram_gb,
        },
        "targets": results,
        "excluded_candidates": excluded,
    }

    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(json.dumps(output, indent=2) + "\n", encoding="utf-8")
    print(f"\nWrote {len(results)} measured targets ({len(excluded)} excluded) to {OUT_JSON}", flush=True)

    if CLEANUP_SANDBOX:
        shutil.rmtree(SANDBOX_ROOT, ignore_errors=True)
        print(f"Cleaned sandbox: {SANDBOX_ROOT}", flush=True)

if __name__ == "__main__":
    main()
PY
