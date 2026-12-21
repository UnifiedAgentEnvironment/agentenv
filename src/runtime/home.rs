use crate::config::{canonical, Config};
use crate::{err, Result};
use fs2::FileExt;
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

pub fn agent_home(agent: &str, config_root: &Path) -> PathBuf {
    config_root.join(".agents").join(agent)
}

fn create_runtime_directory(path: &Path) -> Result<()> {
    match fs::create_dir(path) {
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
    crate::workspace::exclude_agent_homes(config_root)?;
    let runtime = config_root.join(".agents");
    create_runtime_directory(&runtime)?;
    Ok(runtime)
}

pub(super) fn lock_project_home(config_root: &Path) -> Result<File> {
    let path = prepare_runtime_directory(config_root)?.join(".runtime.lock");
    let error = |e| {
        err(19, format!("Cannot lock managed agent homes for {}: {e}. Retry after any other AgentEnv operation finishes.", config_root.display()))
    };
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(error)?;
    file.try_lock_exclusive().map_err(error)?;
    Ok(file)
}

fn ensure_claude_settings(path: &Path) -> Result<()> {
    let settings = path.join("settings.json");
    if settings.exists() {
        let value: Value = serde_json::from_slice(&fs::read(&settings).map_err(|e| err(15, e.to_string()))?)
            .map_err(|e| err(15, format!("Invalid Claude settings.json at {}: {e}. Remove unexpected settings from this managed home.", settings.display())))?;
        value
            .as_object()
            .ok_or_else(|| err(15, "Claude settings.json must be an object"))?;
    }
    Ok(())
}

pub fn ensure_home(agent: &str, config_root: &Path) -> Result<PathBuf> {
    let config_root = canonical(config_root)?;
    prepare_runtime_directory(&config_root)?;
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
    fn managed_claude_home_accepts_valid_settings_and_rejects_invalid_settings() {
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
        assert!(!claude_home_clean(&config));

        fs::write(home.join("settings.json"), r#"{"theme":"sepia"}"#).unwrap();
        assert!(!claude_home_clean(&config));
    }
}
