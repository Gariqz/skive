use std::env;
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
        if let Ok(entries) = std::fs::read_dir(kits_root) {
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

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo:rerun-if-changed=../../assets/brand/skive.rc");
    println!("cargo:rerun-if-changed=../../assets/brand/skive.ico");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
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
