#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![allow(dead_code)]

#[cfg(target_os = "windows")]
mod icons;
#[cfg(target_os = "windows")]
mod logos;
#[cfg(target_os = "windows")]
mod proof;
#[cfg(target_os = "windows")]
mod renderer;
#[cfg(target_os = "windows")]
mod window;

#[cfg(target_os = "windows")]
fn main() {
    use std::path::PathBuf;

    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--render-proof") {
        let dir = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("proofs"));
        match proof::render_all_proofs(&dir) {
            Ok(files) => {
                for f in files {
                    println!("RENDERED: {f}");
                }
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("RENDER ERROR: {e}");
                std::process::exit(1);
            }
        }
    }

    if let Err(e) = window::run_app() {
        eprintln!("Brim error: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {
    println!("brim-win is Windows-only; use brim-cli or Brim.app on macOS/Linux");
}
