#[cfg(unix)]
mod unix {
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::path::Path;
    use std::process::Command;

    fn asset() -> String {
        let architecture = if cfg!(target_arch = "aarch64") {
            "aarch64"
        } else {
            "x86_64"
        };
        let platform = if cfg!(target_os = "macos") {
            "apple-darwin"
        } else {
            "unknown-linux-gnu"
        };
        format!("agentenv-{architecture}-{platform}")
    }

    fn release(root: &Path, location: &str, version: &str, checksum_valid: bool) {
        let directory = root.join(location);
        fs::create_dir_all(&directory).unwrap();
        let name = asset();
        let binary = format!("#!/bin/sh\n[ \"$1\" = --version ] && printf '%s\\n' '{version}'\n");
        fs::write(directory.join(&name), binary.as_bytes()).unwrap();
        let digest = if checksum_valid {
            format!("{:x}", Sha256::digest(binary.as_bytes()))
        } else {
            "0".repeat(64)
        };
        fs::write(
            directory.join(format!("{name}.sha256")),
            format!("{digest}  {name}\n"),
        )
        .unwrap();
    }

    #[test]
    fn installs_latest_updates_pins_tag_and_preserves_binary_on_bad_checksum() {
        let temporary = tempfile::tempdir().unwrap();
        let releases = temporary.path().join("releases");
        let install_dir = temporary.path().join("bin");
        let home = temporary.path().join("home");
        fs::create_dir(&home).unwrap();
        release(&releases, "latest/download", "1.0", true);
        release(&releases, "download/v0.9.0", "0.9.0", true);
        let installer = Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh");
        let run = |args: &[&str]| {
            Command::new("sh")
                .arg(&installer)
                .args(args)
                .args(["--install-dir", install_dir.to_str().unwrap()])
                .env(
                    "AGENTENV_RELEASE_BASE_URL",
                    format!("file://{}", releases.display()),
                )
                .env("HOME", &home)
                .env("AGENTENV_SHELL", "zsh")
                .output()
                .unwrap()
        };
        let version = || {
            String::from_utf8(
                Command::new(install_dir.join("agentenv"))
                    .arg("--version")
                    .output()
                    .unwrap()
                    .stdout,
            )
            .unwrap()
            .trim()
            .to_owned()
        };
        let first = run(&[]);
        assert!(
            first.status.success(),
            "{}",
            String::from_utf8_lossy(&first.stderr)
        );
        let report = String::from_utf8_lossy(&first.stdout);
        for label in [
            ">_",
            "agentenv",
            "INSTALL",
            "Installation complete",
            "Version",
            "Commit",
            "Binary",
        ] {
            assert!(report.contains(label), "{report}");
        }
        assert_eq!(version(), "1.0");
        let profile = home.join(".zshrc");
        assert!(fs::read_to_string(&profile)
            .unwrap()
            .contains("agentenv workspace shell-init zsh"));
        release(&releases, "latest/download", "2.0.0", true);
        assert!(run(&[]).status.success());
        assert_eq!(version(), "2.0.0");
        assert_eq!(
            fs::read_to_string(&profile)
                .unwrap()
                .matches("agentenv workspace shell-init zsh")
                .count(),
            1
        );
        assert!(run(&["v0.9.0"]).status.success());
        assert_eq!(version(), "0.9.0");
        release(&releases, "latest/download", "3.0.0", false);
        let failure = run(&[]);
        assert!(!failure.status.success());
        assert!(String::from_utf8_lossy(&failure.stderr).contains("checksum mismatch"));
        assert_eq!(version(), "0.9.0");
        assert!(!run(&["../bad"]).status.success());
    }

    #[test]
    fn upgrade_invokes_embedded_installer_for_latest_and_tag() {
        let temporary = tempfile::tempdir().unwrap();
        let releases = temporary.path().join("releases");
        let install_dir = temporary.path().join("bin");
        let home = temporary.path().join("home");
        fs::create_dir(&home).unwrap();
        release(&releases, "latest/download", "2.0.0", true);
        release(&releases, "download/v1.5.0", "1.5.0", true);
        let run = |args: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_agentenv"))
                .args(args)
                .env("AGENTENV_INSTALL_DIR", &install_dir)
                .env(
                    "AGENTENV_RELEASE_BASE_URL",
                    format!("file://{}", releases.display()),
                )
                .env("AGENTENV_SHELL", "zsh")
                .env("HOME", &home)
                .output()
                .unwrap()
        };
        let latest = run(&["upgrade"]);
        assert!(
            latest.status.success(),
            "{}",
            String::from_utf8_lossy(&latest.stderr)
        );
        let version = || {
            String::from_utf8(
                Command::new(install_dir.join("agentenv"))
                    .arg("--version")
                    .output()
                    .unwrap()
                    .stdout,
            )
            .unwrap()
            .trim()
            .to_owned()
        };
        assert_eq!(version(), "2.0.0");
        let pinned = run(&["upgrade", "--tag", "v1.5.0"]);
        assert!(
            pinned.status.success(),
            "{}",
            String::from_utf8_lossy(&pinned.stderr)
        );
        assert_eq!(version(), "1.5.0");
        assert_eq!(
            fs::read_to_string(home.join(".zshrc"))
                .unwrap()
                .matches("agentenv workspace shell-init zsh")
                .count(),
            1
        );
    }

    #[test]
    fn upgrade_checks_workspaces_with_the_installed_binary_unless_quiet() {
        let temporary = tempfile::tempdir().unwrap();
        let releases = temporary.path().join("releases");
        let install_dir = temporary.path().join("bin");
        let home = temporary.path().join("home");
        let call = temporary.path().join("migration-call");
        fs::create_dir(&home).unwrap();
        release(&releases, "latest/download", "2.0.0", true);
        let name = asset();
        let directory = releases.join("latest/download");
        let binary = b"#!/bin/sh\ncase \"$1\" in\n--version) echo 2.0.0;;\nworkspace) printf '%s\\n' \"$@\" > \"$MIGRATION_CALL\";;\n*) exit 1;;\nesac\n";
        fs::write(directory.join(&name), binary).unwrap();
        fs::write(
            directory.join(format!("{name}.sha256")),
            format!("{:x}  {name}\n", Sha256::digest(binary)),
        )
        .unwrap();
        let run = |operation: &str, quiet: bool| {
            let mut command = Command::new("sh");
            command
                .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("install.sh"))
                .args(["--no-shell-integration", "--install-dir"])
                .arg(&install_dir)
                .env("AGENTENV_INSTALL_OPERATION", operation)
                .env(
                    "AGENTENV_RELEASE_BASE_URL",
                    format!("file://{}", releases.display()),
                )
                .env("MIGRATION_CALL", &call)
                .env("HOME", &home)
                .env("AGENTENV_INSTALL_QUIET", if quiet { "1" } else { "0" });
            command.output().unwrap()
        };
        assert!(run("INSTALL", false).status.success());
        assert!(!call.exists());
        assert!(run("UPGRADE", true).status.success());
        assert!(!call.exists());
        assert!(run("UPGRADE", false).status.success());
        assert_eq!(fs::read_to_string(call).unwrap(), "workspace\nmigrate\n");
    }
}

#[test]
fn powershell_installer_has_utf8_bom_for_windows_powershell() {
    let bytes = include_bytes!("../install.ps1");
    assert!(bytes.starts_with(&[0xef, 0xbb, 0xbf]));
    assert!(std::str::from_utf8(bytes).is_ok());
}

#[cfg(windows)]
#[test]
fn powershell_installer_parses_on_windows() {
    use std::path::Path;
    use std::process::Command;

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("install.ps1");
    let script = "$source = Get-Content -LiteralPath $env:AGENTENV_INSTALLER_PATH -Raw; $tokens = $null; $errors = $null; [System.Management.Automation.Language.Parser]::ParseInput($source, [ref]$tokens, [ref]$errors) | Out-Null; if ($errors.Count -gt 0) { $errors | Out-String | Write-Error; exit 1 }";
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", script])
        .env("AGENTENV_INSTALLER_PATH", path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
