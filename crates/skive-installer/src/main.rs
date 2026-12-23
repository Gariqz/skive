#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![allow(dead_code)]

mod cli;
mod installer;
mod payload;
#[cfg(target_os = "windows")]
mod ui;
#[cfg(target_os = "windows")]
mod window;

#[cfg(target_os = "windows")]
fn run_cli_command(cmd: cli::CliCommand) -> Result<(), String> {
    match cmd {
        cli::CliCommand::Help => {
            println!("{}", cli::help_text());
            Ok(())
        }
        cli::CliCommand::RenderProof { out_dir } => {
            let files = ui::render_all_proofs(&out_dir)?;
            for file in files {
                println!("RENDERED: {file}");
            }
            Ok(())
        }
        cli::CliCommand::SilentInstall(opts) => {
            let receipt = installer::run_install(&opts, |step, progress, msg| {
                let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u32;
                println!("[{}/4] {pct}% {msg}", step + 1);
            })?;
            println!("Installed Skive to {}", receipt.install_dir.display());
            if opts.launch_after {
                installer::launch_skive_binary(&receipt.install_dir)?;
            }
            Ok(())
        }
        cli::CliCommand::SilentUninstall(opts) => {
            installer::run_uninstall(&opts, |step, progress, msg| {
                let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u32;
                println!("[{}/4] {pct}% {msg}", step + 1);
            })?;
            println!("Uninstalled Skive from {}", opts.install_dir.display());
            Ok(())
        }
        cli::CliCommand::Gui {
            start_uninstall,
            dir_override,
        } => window::run_installer_gui(start_uninstall, dir_override),
    }
}

#[cfg(target_os = "windows")]
fn main() {
    let cmd = match cli::parse_args_from(std::env::args()) {
        Ok(cmd) => cmd,
        Err(err) => {
            eprintln!("Error: {err}\n\n{}", cli::help_text());
            std::process::exit(2);
        }
    };

    if let Err(err) = run_cli_command(cmd) {
        eprintln!("Skive Setup error: {err}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "windows"))]
fn main() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_isolated_flags_map_all_os_side_effects_off() {
        let install_cmd = cli::parse_args_from([
            "skive-setup.exe",
            "--silent-install",
            "--dir",
            r"C:\Temp\SkiveIsolated",
            "--no-registry",
            "--no-shortcuts",
            "--no-autostart",
            "--no-path",
            "--no-launch",
        ])
        .unwrap();

        let cli::CliCommand::SilentInstall(install_opts) = install_cmd else {
            panic!("expected SilentInstall");
        };
        assert!(!install_opts.write_registry);
        assert!(!install_opts.create_shortcut);
        assert!(!install_opts.launch_at_login);
        assert!(!install_opts.add_to_path);
        assert!(!install_opts.launch_after);

        let uninstall_cmd = cli::parse_args_from([
            "skive-setup.exe",
            "--uninstall",
            "--silent",
            "--dir",
            r"C:\Temp\SkiveIsolated",
            "--no-registry",
            "--no-shortcuts",
            "--no-autostart",
            "--no-path",
        ])
        .unwrap();

        let cli::CliCommand::SilentUninstall(uninstall_opts) = uninstall_cmd else {
            panic!("expected SilentUninstall");
        };
        assert!(!uninstall_opts.remove_registry);
        assert!(!uninstall_opts.remove_shortcuts);
        assert!(!uninstall_opts.remove_path);
        assert!(!uninstall_opts.remove_user_data);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn cli_silent_install_and_uninstall_roundtrip_in_isolated_temp_dir() {
        let temp_root = std::env::temp_dir().join(format!(
            "skive-setup-cli-isolated-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp_root);
        let dir_str = temp_root.join("bin").display().to_string();

        let install_cmd = cli::parse_args_from([
            "skive-setup.exe",
            "--silent-install",
            "--dir",
            &dir_str,
            "--no-registry",
            "--no-shortcuts",
            "--no-autostart",
            "--no-path",
            "--no-launch",
        ])
        .unwrap();
        let cli::CliCommand::SilentInstall(install_opts) = install_cmd else {
            panic!("expected SilentInstall");
        };

        let receipt = installer::run_install_with_binaries(
            &install_opts,
            b"gui-bytes",
            b"cli-bytes",
            false,
            |_, _, _| {},
        )
        .unwrap();
        assert!(receipt.install_dir.join("skive.exe").is_file());
        assert!(receipt.install_dir.join("skive-cli.exe").is_file());

        let uninstall_cmd = cli::parse_args_from([
            "skive-setup.exe",
            "--uninstall",
            "--silent",
            "--dir",
            &dir_str,
            "--no-registry",
            "--no-shortcuts",
            "--no-autostart",
            "--no-path",
        ])
        .unwrap();
        let cli::CliCommand::SilentUninstall(uninstall_opts) = uninstall_cmd else {
            panic!("expected SilentUninstall");
        };

        installer::run_uninstall_with_options(&uninstall_opts, false, |_, _, _| {}).unwrap();
        assert!(!receipt.install_dir.join("skive.exe").exists());
        assert!(!receipt.install_dir.join("skive-cli.exe").exists());
        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
