#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![allow(dead_code)]

#[cfg(target_os = "windows")]
mod icons;
#[cfg(target_os = "windows")]
mod logo_masks;
#[cfg(target_os = "windows")]
mod logos;
#[cfg(all(target_os = "windows", feature = "proof"))]
mod png;
#[cfg(all(target_os = "windows", feature = "proof"))]
mod proof;
#[cfg(target_os = "windows")]
mod renderer;
#[cfg(target_os = "windows")]
mod sdf;
#[cfg(target_os = "windows")]
mod text;
#[cfg(target_os = "windows")]
mod window;

#[cfg(target_os = "windows")]
fn main() {
    let args: Vec<String> = std::env::args().collect();

    #[cfg(feature = "proof")]
    if let Some(pos) = args.iter().position(|a| a == "--render-proof") {
        let dir = args
            .get(pos + 1)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("proofs"));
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

    let no_splash = args.iter().any(|a| a == "--no-splash");
    if let Err(e) = window::run_app(no_splash) {
        eprintln!("Skive error: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {
    println!("skive-win is Windows-only; use skive-cli or Skive.app on macOS/Linux");
}
