use super::super::*;
use std::io::Write;
use std::process::{Command, Stdio};

pub(crate) fn run(args: &Args) -> Result<i32> {
    if args.json {
        return Err(err(
            2,
            "agentenv upgrade runs the release installer and does not support --json.",
        ));
    }
    let (tag, build_run) = match args.command.as_slice() {
        [_] => (None, None),
        [_, option, value] if option == "--tag" => (Some(value.as_str()), None),
        [_, option, value] if option == "--build" => (None, Some(value.as_str())),
        _ => return Err(err(2, "Usage: agentenv upgrade [--tag TAG]")),
    };
    if tag.is_some_and(|tag| {
        tag.is_empty()
            || !tag
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
    }) {
        return Err(err(
            2,
            "Release tag may contain only letters, numbers, '.', '_', and '-'.",
        ));
    }
    if build_run.is_some_and(|run| run.is_empty() || !run.chars().all(|c| c.is_ascii_digit())) {
        return Err(err(2, "GitHub Actions build ID must contain only digits."));
    }
    let executable = std::env::current_exe()
        .map_err(|error| err(1, format!("Cannot locate AgentEnv executable: {error}")))?;
    let install_dir = std::env::var_os("AGENTENV_INSTALL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            executable
                .parent()
                .expect("executable parent")
                .to_path_buf()
        });

    #[cfg(unix)]
    {
        let mut installer = tempfile::NamedTempFile::new()
            .map_err(|error| err(1, format!("Cannot stage installer: {error}")))?;
        installer
            .write_all(include_bytes!("../../../install.sh"))
            .map_err(|error| err(1, format!("Cannot write installer: {error}")))?;
        let mut command = Command::new("sh");
        command
            .arg(installer.path())
            .arg("--install-dir")
            .arg(&install_dir)
            .env("AGENTENV_INSTALL_OPERATION", "UPGRADE")
            .env("AGENTENV_PREVIOUS_VERSION", env!("CARGO_PKG_VERSION"));
        if args.quiet {
            command.env("AGENTENV_INSTALL_QUIET", "1");
        }
        if let Some(tag) = tag {
            command.arg("--tag").arg(tag);
        }
        if let Some(run) = build_run {
            command.arg("--build").arg(run);
        }
        if args.quiet {
            command.stdout(Stdio::null());
        }
        let status = command
            .status()
            .map_err(|error| err(1, format!("Cannot run installer: {error}")))?;
        Ok(status.code().unwrap_or(1))
    }

    #[cfg(windows)]
    {
        use std::{io::IsTerminal, os::windows::process::CommandExt};

        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        let interactive = !args.quiet
            && std::io::stdin().is_terminal()
            && std::io::stdout().is_terminal()
            && std::io::stderr().is_terminal();
        let mut installer = tempfile::Builder::new()
            .prefix("agentenv-upgrade-")
            .suffix(".ps1")
            .tempfile()
            .map_err(|error| err(1, format!("Cannot stage installer: {error}")))?;
        installer
            .write_all(include_bytes!("../../../install.ps1"))
            .map_err(|error| err(1, format!("Cannot write installer: {error}")))?;
        let path = installer
            .into_temp_path()
            .keep()
            .map_err(|error| err(1, format!("Cannot retain installer: {error}")))?;
        let mut command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&path)
            .arg("-InstallDir")
            .arg(&install_dir)
            .arg("-ParentPid")
            .arg(std::process::id().to_string())
            .arg("-CleanupSelf")
            .env("AGENTENV_INSTALL_OPERATION", "UPGRADE")
            .env("AGENTENV_PREVIOUS_VERSION", env!("CARGO_PKG_VERSION"));
        if args.quiet {
            command.env("AGENTENV_INSTALL_QUIET", "1");
        }
        if let Some(tag) = tag {
            command.arg("-Tag").arg(tag);
        }
        if let Some(run) = build_run {
            command.arg("-BuildRun").arg(run);
        }
        if args.quiet {
            command.stdout(Stdio::null());
        }
        if interactive {
            // The installer waits for this process to exit before replacing the executable.
            // Give it a console so its prompt does not compete with the original shell.
            command.creation_flags(CREATE_NEW_CONSOLE);
        }
        command
            .spawn()
            .map_err(|error| err(1, format!("Cannot launch installer: {error}")))?;
        if interactive {
            println!("AgentEnv upgrade opened in a separate console. Press Enter there when it finishes.");
        } else if !args.quiet {
            println!(
                "AgentEnv upgrade started. The installer will replace {} after this process exits.",
                executable.display()
            );
        }
        Ok(0)
    }
}
