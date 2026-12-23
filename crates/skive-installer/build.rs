use flate2::write::DeflateEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

fn rc_arch_dir() -> &'static str {
    match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(p) = env::var("RC_EXE") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    let arch = rc_arch_dir();
    let kits_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if kits_root.exists() {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = fs::read_dir(kits_root) {
            for ent in entries.flatten() {
                let rc = ent.path().join(arch).join("rc.exe");
                if rc.exists() {
                    candidates.push(rc);
                }
            }
        }
        candidates.sort();
        if let Some(latest) = candidates.pop() {
            return Some(latest);
        }
        let fallback = kits_root.join(arch).join("rc.exe");
        if fallback.exists() {
            return Some(fallback);
        }
    }
    Some(PathBuf::from("rc.exe"))
}

fn compile_windows_resources(manifest_dir: &Path, out_dir: &Path) {
    println!("cargo:rerun-if-changed=../../assets/brand/skive.rc");
    println!("cargo:rerun-if-changed=../../assets/brand/skive.ico");

    let brand_dir = manifest_dir
        .join("..")
        .join("..")
        .join("assets")
        .join("brand");
    let rc_path = brand_dir.join("skive.rc");
    let ico_path = brand_dir.join("skive.ico");
    let res_path = out_dir.join("skive.res");

    if !rc_path.exists() || !ico_path.exists() {
        panic!(
            "Missing brand resources before Windows build: rc={}, ico={}",
            rc_path.display(),
            ico_path.display()
        );
    }

    let rc_exe = find_rc_exe().expect("rc.exe not found");
    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/i")
        .arg(&brand_dir)
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status()
        .unwrap_or_else(|e| panic!("Failed to spawn {:?}: {e}", rc_exe));
    if !status.success() {
        panic!("rc.exe failed with status {status}");
    }

    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn deflate_compress(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(bytes)
        .expect("deflate write_all failed");
    encoder.finish().expect("deflate finish failed")
}

fn payload_search_dirs(manifest_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(explicit) = env::var("SKIVE_INSTALLER_PAYLOAD_DIR") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            dirs.push(PathBuf::from(trimmed));
        }
    }
    if let Ok(target_dir) = env::var("CARGO_TARGET_DIR") {
        let trimmed = target_dir.trim();
        if !trimmed.is_empty() {
            dirs.push(PathBuf::from(trimmed).join("release"));
        }
    }
    let workspace_release = manifest_dir
        .join("..")
        .join("..")
        .join("target")
        .join("release");
    dirs.push(workspace_release);
    dirs
}

fn find_payload_pair(search_dirs: &[PathBuf]) -> Option<(PathBuf, PathBuf)> {
    for dir in search_dirs {
        let skive_exe = dir.join("skive.exe");
        let skive_cli = dir.join("skive-cli.exe");
        if skive_exe.is_file() && skive_cli.is_file() {
            return Some((skive_exe, skive_cli));
        }
    }
    None
}

fn generate_payloads(manifest_dir: &Path, out_dir: &Path) {
    println!("cargo:rerun-if-env-changed=SKIVE_INSTALLER_PAYLOAD_DIR");
    println!("cargo:rerun-if-env-changed=SKIVE_REQUIRE_PAYLOAD");
    println!("cargo:rerun-if-env-changed=CARGO_TARGET_DIR");
    println!("cargo:rerun-if-changed=../../assets/brand/skive-icon-128.png");
    println!("cargo:rerun-if-changed=../../assets/brand/skive-mark-64.png");

    let search_dirs = payload_search_dirs(manifest_dir);
    let payload_rs_path = out_dir.join("payload.rs");

    if let Some((skive_exe_path, skive_cli_path)) = find_payload_pair(&search_dirs) {
        println!("cargo:rerun-if-changed={}", skive_exe_path.display());
        println!("cargo:rerun-if-changed={}", skive_cli_path.display());

        let skive_bytes = fs::read(&skive_exe_path)
            .unwrap_or_else(|e| panic!("Failed to read {}: {e}", skive_exe_path.display()));
        let cli_bytes = fs::read(&skive_cli_path)
            .unwrap_or_else(|e| panic!("Failed to read {}: {e}", skive_cli_path.display()));

        let skive_sha = sha256_hex(&skive_bytes);
        let cli_sha = sha256_hex(&cli_bytes);
        let skive_size = skive_bytes.len() as u64;
        let cli_size = cli_bytes.len() as u64;

        let skive_deflate = deflate_compress(&skive_bytes);
        let cli_deflate = deflate_compress(&cli_bytes);

        fs::write(out_dir.join("skive.exe.deflate"), &skive_deflate)
            .expect("Failed to write skive.exe.deflate");
        fs::write(out_dir.join("skive-cli.exe.deflate"), &cli_deflate)
            .expect("Failed to write skive-cli.exe.deflate");

        let generated = format!(
            "pub const HAS_EMBEDDED_PAYLOAD: bool = true;\n\
             pub const SKIVE_EXE_COMPRESSED: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/skive.exe.deflate\"));\n\
             pub const SKIVE_EXE_SHA256: &str = \"{skive_sha}\";\n\
             pub const SKIVE_EXE_SIZE: u64 = {skive_size};\n\
             pub const SKIVE_CLI_COMPRESSED: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/skive-cli.exe.deflate\"));\n\
             pub const SKIVE_CLI_SHA256: &str = \"{cli_sha}\";\n\
             pub const SKIVE_CLI_SIZE: u64 = {cli_size};\n"
        );
        fs::write(&payload_rs_path, generated).expect("Failed to write payload.rs");
    } else {
        for dir in &search_dirs {
            println!("cargo:rerun-if-changed={}", dir.join("skive.exe").display());
            println!("cargo:rerun-if-changed={}", dir.join("skive-cli.exe").display());
        }

        if env::var("SKIVE_REQUIRE_PAYLOAD").as_deref() == Ok("1") {
            let searched: Vec<String> = search_dirs
                .iter()
                .map(|d| d.display().to_string())
                .collect();
            panic!(
                "SKIVE_REQUIRE_PAYLOAD=1 is set, but skive.exe and skive-cli.exe were not found in: {}",
                searched.join(", ")
            );
        }

        let generated = "pub const HAS_EMBEDDED_PAYLOAD: bool = false;\n\
             pub const SKIVE_EXE_COMPRESSED: &[u8] = &[];\n\
             pub const SKIVE_EXE_SHA256: &str = \"\";\n\
             pub const SKIVE_EXE_SIZE: u64 = 0;\n\
             pub const SKIVE_CLI_COMPRESSED: &[u8] = &[];\n\
             pub const SKIVE_CLI_SHA256: &str = \"\";\n\
             pub const SKIVE_CLI_SIZE: u64 = 0;\n";
        fs::write(&payload_rs_path, generated).expect("Failed to write empty payload.rs");
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        compile_windows_resources(&manifest_dir, &out_dir);
    }

    generate_payloads(&manifest_dir, &out_dir);
}
