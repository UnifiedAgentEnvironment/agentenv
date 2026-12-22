use super::defaults::write_settings;
use super::home::agent_home;
use crate::{err, Result};
use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::Output;
use toml_edit::DocumentMut;

#[cfg(not(unix))]
fn copy_cache(source: &Path, destination: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| err(12, format!("Cannot inspect {}: {error}", source.display())))?;
    if metadata.file_type().is_symlink() {
        return Err(err(
            12,
            format!(
                "Cannot copy symbolic link in native cache: {}",
                source.display()
            ),
        ));
    }
    if metadata.is_dir() {
        if destination.exists() && fs::symlink_metadata(destination).is_ok_and(|m| !m.is_dir()) {
            return Err(err(
                12,
                format!("Unsafe cache destination {}", destination.display()),
            ));
        }
        fs::create_dir_all(destination).map_err(|error| {
            err(
                12,
                format!("Cannot create {}: {error}", destination.display()),
            )
        })?;
        for entry in fs::read_dir(source).map_err(|error| err(12, error.to_string()))? {
            let entry = entry.map_err(|error| err(12, error.to_string()))?;
            copy_cache(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        if fs::symlink_metadata(destination).is_ok_and(|m| !m.is_file()) {
            return Err(err(
                12,
                format!("Unsafe cache destination {}", destination.display()),
            ));
        }
        fs::copy(source, destination)
            .map_err(|error| err(12, format!("Cannot copy {}: {error}", source.display())))?;
    } else {
        return Err(err(
            12,
            format!("Unsupported cache entry {}", source.display()),
        ));
    }
    Ok(())
}

/// Codex's plugin commands write to CODEX_HOME/config.toml. Run them with a
/// temporary configuration, share only runtime caches, and keep the resulting
/// marketplace and plugin declarations in the checkout.
pub(super) fn mutate<S: AsRef<OsStr>>(
    directory: &Path,
    config_root: &Path,
    args: &[S],
) -> Result<Output> {
    let executable =
        crate::find_executable("codex").ok_or_else(|| err(12, "Codex CLI is unavailable."))?;
    let project = directory.join(".codex/config.toml");
    crate::workspace::validate_parent(&project, directory)?;
    super::defaults::regular_destination(&project)?;
    let original = if project.exists() {
        Some(fs::read(&project).map_err(|error| err(12, error.to_string()))?)
    } else {
        None
    };
    let stage = tempfile::tempdir().map_err(|error| err(12, error.to_string()))?;
    let staged_config = stage.path().join("config.toml");
    fs::write(&staged_config, original.as_deref().unwrap_or_default())
        .map_err(|error| err(12, error.to_string()))?;
    let home = agent_home("codex", config_root);
    #[cfg(not(unix))]
    let mut copied: Vec<&str> = Vec::new();
    for name in ["plugins", ".tmp"] {
        let source = home.join(name);
        match fs::symlink_metadata(&source) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(err(12, format!("Unsafe native cache {}", source.display()))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&source).map_err(|error| err(12, error.to_string()))?;
            }
            Err(error) => return Err(err(12, error.to_string())),
        }
        let target = stage.path().join(name);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&source, &target).map_err(|error| err(12, error.to_string()))?;
        #[cfg(windows)]
        if std::os::windows::fs::symlink_dir(&source, &target).is_err() {
            copy_cache(&source, &target)?;
            copied.push(name);
        }
        #[cfg(not(any(unix, windows)))]
        {
            copy_cache(&source, &target)?;
            copied.push(name);
        }
    }
    let auth = home.join("auth.json");
    if fs::symlink_metadata(&auth).is_ok_and(|metadata| metadata.is_file()) {
        fs::copy(&auth, stage.path().join("auth.json"))
            .map_err(|error| err(12, error.to_string()))?;
    }
    let output = std::process::Command::new(executable)
        .current_dir(stage.path())
        .env_remove("CLAUDE_CONFIG_DIR")
        .env("CODEX_HOME", stage.path())
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()
        .map_err(|error| err(12, format!("Cannot run Codex: {error}")))?;
    if !output.status.success() {
        return Ok(output);
    }
    #[cfg(not(unix))]
    for name in copied {
        copy_cache(&stage.path().join(name), &home.join(name))?;
    }
    let text = fs::read_to_string(&staged_config).map_err(|error| err(12, error.to_string()))?;
    let staged = text
        .parse::<DocumentMut>()
        .map_err(|error| err(12, format!("Invalid staged Codex config: {error}")))?;
    let mut current = std::str::from_utf8(original.as_deref().unwrap_or_default())
        .map_err(|error| err(12, error.to_string()))?
        .parse::<DocumentMut>()
        .map_err(|error| err(12, format!("Invalid {}: {error}", project.display())))?;
    for key in ["marketplaces", "plugins"] {
        if let Some(value) = staged.get(key) {
            current.as_table_mut().insert(key, value.clone());
        } else {
            current.as_table_mut().remove(key);
        }
    }
    let updated = current.to_string();
    if updated.as_bytes() != original.as_deref().unwrap_or_default() {
        if fs::read(&project).ok() != original {
            return Err(err(
                12,
                format!(
                    "{} changed during the Codex operation. Review it and retry.",
                    project.display()
                ),
            ));
        }
        if let Some(parent) = project.parent() {
            fs::create_dir_all(parent).map_err(|error| err(12, error.to_string()))?;
        }
        write_settings(&project, updated.as_bytes())?;
    }
    Ok(output)
}
