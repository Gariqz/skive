use crate::installer::{InstallOptions, UninstallOptions};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Gui {
        start_uninstall: bool,
        dir_override: Option<PathBuf>,
    },
    RenderProof {
        out_dir: PathBuf,
    },
    SilentInstall(InstallOptions),
    SilentUninstall(UninstallOptions),
    Help,
}

pub fn help_text() -> &'static str {
    "Skive Setup\n\
     Usage:\n\
       skive-setup.exe [options]\n\n\
     Options:\n\
       --render-proof <dir>   Render installer UI PNG proofs without OS changes\n\
       --uninstall            Open uninstaller view (or headless with --silent)\n\
       --silent-install       Install without UI\n\
       --silent               Run --uninstall without UI\n\
       --dir <path>           Override installation directory\n\
       --no-shortcuts         Skip Start Menu shortcut\n\
       --no-autostart         Skip launch at sign-in registration\n\
       --no-path              Skip user PATH update\n\
       --no-registry          Skip Windows Apps uninstall registration\n\
       --no-launch            Do not launch Skive after silent install\n\
       --remove-data          Remove local config and saved accounts during uninstall\n\
       -h, --help             Show this message"
}

pub fn parse_args_from<I, S>(args: I) -> Result<CliCommand, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut i = 1usize;

    let mut render_proof: Option<PathBuf> = None;
    let mut uninstall = false;
    let mut silent_install = false;
    let mut silent = false;
    let mut dir_override: Option<PathBuf> = None;
    let mut no_shortcuts = false;
    let mut no_autostart = false;
    let mut no_path = false;
    let mut no_registry = false;
    let mut no_launch = false;
    let mut remove_data = false;

    while i < raw.len() {
        let arg = raw[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--render-proof" => {
                let next_dir = raw
                    .get(i + 1)
                    .filter(|next| !next.starts_with('-'))
                    .map(|next| {
                        i += 1;
                        PathBuf::from(next)
                    })
                    .unwrap_or_else(|| PathBuf::from("proofs"));
                render_proof = Some(next_dir);
            }
            "--uninstall" => uninstall = true,
            "--silent-install" => silent_install = true,
            "--silent" => silent = true,
            "--dir" => {
                let Some(val) = raw.get(i + 1) else {
                    return Err("Missing path after --dir".to_string());
                };
                if val.trim().is_empty() {
                    return Err("Empty path after --dir".to_string());
                }
                dir_override = Some(PathBuf::from(val));
                i += 1;
            }
            "--no-shortcuts" => no_shortcuts = true,
            "--no-autostart" => no_autostart = true,
            "--no-path" => no_path = true,
            "--no-registry" => no_registry = true,
            "--no-launch" => no_launch = true,
            "--remove-data" => remove_data = true,
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }

    if let Some(out_dir) = render_proof {
        return Ok(CliCommand::RenderProof { out_dir });
    }

    if uninstall && silent_install {
        return Err("Cannot combine --uninstall with --silent-install".to_string());
    }

    if uninstall {
        if silent {
            let mut opts = UninstallOptions::default();
            if let Some(dir) = dir_override {
                opts.install_dir = dir;
            }
            opts.remove_shortcuts = !no_shortcuts;
            opts.remove_path = !no_path;
            opts.remove_registry = !no_registry;
            opts.remove_user_data = remove_data;
            return Ok(CliCommand::SilentUninstall(opts));
        }
        return Ok(CliCommand::Gui {
            start_uninstall: true,
            dir_override,
        });
    }

    if silent_install {
        let mut opts = InstallOptions::default();
        if let Some(dir) = dir_override {
            opts.install_dir = dir;
        }
        opts.create_shortcut = !no_shortcuts;
        opts.launch_at_login = !no_autostart;
        opts.add_to_path = !no_path;
        opts.write_registry = !no_registry;
        opts.launch_after = !no_launch;
        opts.remove_user_data_on_uninstall = remove_data;
        return Ok(CliCommand::SilentInstall(opts));
    }

    if silent {
        return Err("--silent must be used with --uninstall (or use --silent-install)".to_string());
    }

    Ok(CliCommand::Gui {
        start_uninstall: false,
        dir_override,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default_gui() {
        let cmd = parse_args_from(["skive-setup.exe"]).unwrap();
        assert_eq!(
            cmd,
            CliCommand::Gui {
                start_uninstall: false,
                dir_override: None,
            }
        );
    }

    #[test]
    fn parses_render_proof_with_and_without_dir() {
        let cmd = parse_args_from(["skive-setup.exe", "--render-proof", "out-proofs"]).unwrap();
        assert_eq!(
            cmd,
            CliCommand::RenderProof {
                out_dir: PathBuf::from("out-proofs"),
            }
        );

        let cmd_default = parse_args_from(["skive-setup.exe", "--render-proof"]).unwrap();
        assert_eq!(
            cmd_default,
            CliCommand::RenderProof {
                out_dir: PathBuf::from("proofs"),
            }
        );
    }

    #[test]
    fn parses_silent_install_flags() {
        let cmd = parse_args_from([
            "skive-setup.exe",
            "--silent-install",
            "--dir",
            r"C:\Temp\SkiveTest",
            "--no-shortcuts",
            "--no-autostart",
            "--no-path",
            "--no-registry",
            "--no-launch",
        ])
        .unwrap();

        let CliCommand::SilentInstall(opts) = cmd else {
            panic!("expected SilentInstall");
        };
        assert_eq!(opts.install_dir, PathBuf::from(r"C:\Temp\SkiveTest"));
        assert!(!opts.create_shortcut);
        assert!(!opts.launch_at_login);
        assert!(!opts.add_to_path);
        assert!(!opts.write_registry);
        assert!(!opts.launch_after);
    }

    #[test]
    fn parses_uninstall_gui_and_silent() {
        let gui = parse_args_from(["skive-setup.exe", "--uninstall"]).unwrap();
        assert_eq!(
            gui,
            CliCommand::Gui {
                start_uninstall: true,
                dir_override: None,
            }
        );

        let silent = parse_args_from([
            "skive-setup.exe",
            "--uninstall",
            "--silent",
            "--dir",
            r"C:\Temp\SkiveTest",
            "--no-registry",
            "--no-path",
            "--no-shortcuts",
            "--remove-data",
        ])
        .unwrap();
        let CliCommand::SilentUninstall(opts) = silent else {
            panic!("expected SilentUninstall");
        };
        assert_eq!(opts.install_dir, PathBuf::from(r"C:\Temp\SkiveTest"));
        assert!(!opts.remove_registry);
        assert!(!opts.remove_path);
        assert!(!opts.remove_shortcuts);
        assert!(opts.remove_user_data);
    }

    #[test]
    fn rejects_invalid_flag_combinations() {
        assert!(parse_args_from(["skive-setup.exe", "--dir"]).is_err());
        assert!(parse_args_from(["skive-setup.exe", "--unknown"]).is_err());
        assert!(parse_args_from(["skive-setup.exe", "--silent"]).is_err());
        assert!(parse_args_from(["skive-setup.exe", "--uninstall", "--silent-install"]).is_err());
    }
}
