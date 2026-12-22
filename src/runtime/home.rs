use crate::config::{canonical, Config};
use crate::{err, Result};
use fs2::FileExt;
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn agent_home(agent: &str, config_root: &Path) -> PathBuf {
    config_root.join(".agenthome").join(agent)
}

fn create_runtime_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    let result = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(path)
    };
    #[cfg(not(unix))]
    let result = fs::create_dir(path);
    match result {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
                return Ok(());
            }
            Err(err(
                15,
                format!(
                    "Managed runtime path {} must be a directory.",
                    path.display()
                ),
            ))
        }
        Err(e) => Err(err(
            15,
            format!(
                "Cannot create managed runtime directory {}: {e}",
                path.display()
            ),
        )),
    }
}

fn prepare_runtime_directory(config_root: &Path) -> Result<PathBuf> {
    require_untracked(config_root, &[".agenthome"])?;
    let runtime = config_root.join(".agenthome");
    create_runtime_directory(&runtime)?;
    Ok(runtime)
}

pub(super) fn lock_project_home(config_root: &Path) -> Result<File> {
    let path = prepare_runtime_directory(config_root)?.join(".runtime.lock");
    let error = |e| {
        err(19, format!("Cannot lock managed agent homes for {}: {e}. Retry after any other AgentEnv operation finishes.", config_root.display()))
    };
    if let Ok(metadata) = fs::symlink_metadata(&path) {
        if !metadata.is_file() {
            return Err(err(19, format!("Unsafe runtime lock {}.", path.display())));
        }
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(error)?;
    file.try_lock_exclusive().map_err(error)?;
    crate::workspace::exclude_agent_homes(config_root)?;
    Ok(file)
}

fn require_untracked(root: &Path, paths: &[&str]) -> Result<()> {
    let repository = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .map_err(|error| {
            err(
                15,
                format!("Cannot check Git tracking for {}: {error}", root.display()),
            )
        })?;
    if !repository.status.success() {
        let detail = String::from_utf8_lossy(&repository.stderr);
        if detail.contains("not a git repository") {
            return Ok(());
        }
        return Err(err(
            15,
            format!(
                "Cannot check Git tracking for {}: {}",
                root.display(),
                detail.trim()
            ),
        ));
    }
    let output = Command::new("git")
        .arg("--literal-pathspecs")
        .arg("-C")
        .arg(root)
        .arg("ls-files")
        .arg("--")
        .args(paths)
        .output()
        .map_err(|error| err(15, format!("Cannot check tracked managed homes: {error}")))?;
    if !output.status.success() || !output.stdout.is_empty() {
        return Err(err(15, format!("Managed home contains tracked files or Git inspection failed in {}: {}. Review the index before using managed homes.", root.display(), String::from_utf8_lossy(&output.stdout).trim())));
    }
    Ok(())
}

fn ensure_claude_settings(path: &Path) -> Result<()> {
    let settings = path.join("settings.json");
    if settings.exists() {
        let bytes = fs::read(&settings).map_err(|e| err(15, e.to_string()))?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|e| {
            err(
                15,
                format!(
                    "Invalid Claude settings.json at {}: {e}. Fix the JSON before retrying.",
                    settings.display()
                ),
            )
        })?;
        value
            .as_object()
            .ok_or_else(|| err(15, "Claude settings.json must be an object"))?;
    }
    Ok(())
}

pub fn ensure_home(agent: &str, config_root: &Path) -> Result<PathBuf> {
    let config_root = canonical(config_root)?;
    prepare_runtime_directory(&config_root)?;
    crate::workspace::exclude_agent_homes(&config_root)?;
    let path = agent_home(agent, &config_root);
    create_runtime_directory(&path)?;
    if agent == "claude" {
        ensure_claude_settings(&path)?;
    }
    Ok(path)
}

pub fn claude_home_clean(config: &Config) -> bool {
    let path = agent_home("claude", &config.root);
    if super::defaults::allowed_claude_keys(&path).is_none() {
        return false;
    }
    let settings = path.join("settings.json");
    if !settings.exists() {
        return true;
    }
    fs::read_to_string(settings)
        .is_ok_and(|text| crate::profiles::validate_native_settings("claude-code", &text).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_claude_home_accepts_unknown_settings_and_rejects_invalid_json() {
        let root = tempfile::tempdir().unwrap();
        let config = crate::config::validate_text(
            root.path(),
            "apiVersion: uae@v2\nid: demo\nprojectLayout: single\nagents: [claude-code]\nproject:\n  specification: {type: openspec, path: openspec}\n",
        )
        .unwrap();
        let home = agent_home("claude", &config.root);
        fs::create_dir_all(home.join(".agentenv")).unwrap();
        fs::write(home.join(".agentenv/default-settings-keys.json"), "[]").unwrap();
        fs::write(
            home.join("settings.json"),
            r#"{"theme":"dark","cleanupPeriodDays":30}"#,
        )
        .unwrap();
        assert!(claude_home_clean(&config));

        fs::write(
            home.join("settings.json"),
            r#"{"theme":"dark","unknownSetting":true}"#,
        )
        .unwrap();
        assert!(claude_home_clean(&config));

        fs::write(home.join("settings.json"), r#"{"theme":"sepia"}"#).unwrap();
        assert!(claude_home_clean(&config));

        fs::write(home.join("settings.json"), "{").unwrap();
        assert!(!claude_home_clean(&config));
    }
}
