use crate::config::canonical;
use crate::{err, Result};
use fs2::FileExt;
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn agent_home(agent: &str, config_root: &Path) -> PathBuf {
    config_root.join(".agentenv/.homedirs").join(agent)
}

/// AgentEnv ownership records are separate from the native agent homes.
pub(super) fn agent_state(agent: &str, config_root: &Path) -> PathBuf {
    config_root.join(".agentenv/.states").join(agent)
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

fn prepare_storage_parent(root: &Path) -> Result<()> {
    require_untracked(
        root,
        &[
            ".agenthome",
            ".agentenv-state",
            ".agentenv-states",
            ".agentenv/.homedirs",
            ".agentenv/.states",
        ],
    )?;
    create_runtime_directory(&root.join(".agentenv"))
}

fn directory_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(err(
            15,
            format!("Managed path {} must be a real directory.", path.display()),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(err(
            15,
            format!("Cannot inspect {}: {error}", path.display()),
        )),
    }
}

pub fn storage_migration_pending(root: &Path) -> bool {
    [".agenthome", ".agentenv-state", ".agentenv-states"]
        .iter()
        .any(|name| fs::symlink_metadata(root.join(name)).is_ok())
}

/// Check the required directories without creating them.
pub fn storage_structure_current(root: &Path) -> bool {
    !storage_migration_pending(root)
        && [".agentenv/.homedirs", ".agentenv/.states"]
            .iter()
            .all(|name| {
                fs::symlink_metadata(root.join(name)).is_ok_and(|metadata| metadata.is_dir())
            })
}

fn storage_lock(directory: &Path) -> Result<File> {
    let path = directory.join(".runtime.lock");
    if let Ok(metadata) = fs::symlink_metadata(&path) {
        if !metadata.is_file() {
            return Err(err(19, format!("Unsafe runtime lock {}.", path.display())));
        }
    }
    let error = |e| {
        err(
            19,
            format!(
                "Cannot lock {}: {e}. Retry after other AgentEnv operations finish.",
                path.display()
            ),
        )
    };
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(error)?;
    file.try_lock_exclusive().map_err(error)?;
    Ok(file)
}

fn rebase_paths(value: &mut Value, old: &Path, new: &Path) -> bool {
    match value {
        Value::String(text) => {
            let Ok(suffix) = Path::new(text).strip_prefix(old) else {
                return false;
            };
            *text = new.join(suffix).to_string_lossy().into_owned();
            true
        }
        Value::Array(values) => {
            let mut changed = false;
            for item in values {
                changed |= rebase_paths(item, old, new);
            }
            changed
        }
        Value::Object(values) => {
            let mut changed = false;
            for item in values.values_mut() {
                changed |= rebase_paths(item, old, new);
            }
            changed
        }
        _ => false,
    }
}

// Native Claude registries and AgentEnv ownership records can contain absolute
// cache paths. Rebase only these structured records, leaving session history intact.
fn rebase_storage_records(root: &Path) -> Result<()> {
    let old = root.join(".agenthome");
    let new = root.join(".agentenv/.homedirs");
    let mut records = vec![
        new.join("claude/plugins/known_marketplaces.json"),
        new.join("claude/plugins/installed_plugins.json"),
    ];
    for agent in ["codex", "claude"] {
        for name in [
            "plugins.json",
            "marketplaces.json",
            "marketplace-intent.json",
        ] {
            records.push(new.join(agent).join(".agentenv").join(name));
            records.push(agent_state(agent, root).join(name));
        }
    }
    for path in records {
        crate::workspace::validate_parent(&path, root)?;
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                return Err(err(
                    15,
                    format!("Unsafe runtime record {}.", path.display()),
                ))
            }
            Err(error) => {
                return Err(err(
                    15,
                    format!("Cannot inspect {}: {error}", path.display()),
                ))
            }
        }
        let bytes = fs::read(&path)
            .map_err(|error| err(15, format!("Cannot read {}: {error}", path.display())))?;
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|error| {
            err(
                15,
                format!("Invalid runtime record {}: {error}", path.display()),
            )
        })?;
        if rebase_paths(&mut value, &old, &new) {
            let mut staged = tempfile::NamedTempFile::new_in(path.parent().expect("record parent"))
                .map_err(|error| err(15, error.to_string()))?;
            staged
                .as_file()
                .set_permissions(
                    fs::metadata(&path)
                        .map_err(|error| err(15, error.to_string()))?
                        .permissions(),
                )
                .map_err(|error| err(15, error.to_string()))?;
            serde_json::to_writer_pretty(&mut staged, &value)
                .map_err(|error| err(15, error.to_string()))?;
            staged
                .write_all(b"\n")
                .map_err(|error| err(15, error.to_string()))?;
            staged.persist(&path).map_err(|error| {
                err(
                    15,
                    format!("Cannot update {}: {}", path.display(), error.error),
                )
            })?;
        }
    }
    Ok(())
}

fn prepare_runtime_directory(config_root: &Path) -> Result<()> {
    prepare_storage_parent(config_root)?;
    if directory_exists(&config_root.join(".agenthome"))?
        || directory_exists(&config_root.join(".agentenv-state"))?
        || directory_exists(&config_root.join(".agentenv-states"))?
    {
        return Err(err(
            15,
            "Legacy AgentEnv storage remains. Run agentenv apply to move it.",
        ));
    }
    create_runtime_directory(&config_root.join(".agentenv/.homedirs"))?;
    create_runtime_directory(&config_root.join(".agentenv/.states"))
}

pub(super) struct ProjectLock {
    _current: File,
    _legacy: Option<File>,
}

struct StorageLayout {
    old_home: PathBuf,
    old_state: PathBuf,
    home: PathBuf,
    state: PathBuf,
    has_old_home: bool,
    has_old_state: bool,
}

fn storage_layout(config_root: &Path) -> Result<StorageLayout> {
    require_untracked(
        config_root,
        &[
            ".agenthome",
            ".agentenv-state",
            ".agentenv-states",
            ".agentenv/.homedirs",
            ".agentenv/.states",
        ],
    )?;
    directory_exists(&config_root.join(".agentenv"))?;
    let old_home = config_root.join(".agenthome");
    let singular_state = config_root.join(".agentenv-state");
    let plural_state = config_root.join(".agentenv-states");
    let has_singular_state = directory_exists(&singular_state)?;
    let has_plural_state = directory_exists(&plural_state)?;
    if has_singular_state && has_plural_state {
        return Err(err(
            15,
            format!(
                "Both {} and {} exist. Review them before moving AgentEnv storage.",
                singular_state.display(),
                plural_state.display()
            ),
        ));
    }
    let old_state = if has_plural_state {
        plural_state
    } else {
        singular_state
    };
    let home = config_root.join(".agentenv/.homedirs");
    let state = config_root.join(".agentenv/.states");
    let has_old_home = directory_exists(&old_home)?;
    let has_old_state = has_singular_state || has_plural_state;
    for (old, new, exists) in [
        (&old_home, &home, has_old_home),
        (&old_state, &state, has_old_state),
    ] {
        if directory_exists(new)? && exists {
            return Err(err(
                15,
                format!(
                    "Both {} and {} exist. Review them before moving AgentEnv storage.",
                    old.display(),
                    new.display()
                ),
            ));
        }
    }
    Ok(StorageLayout {
        old_home,
        old_state,
        home,
        state,
        has_old_home,
        has_old_state,
    })
}

/// Inspect legacy storage without changing any project files.
pub fn validate_storage_migration(config_root: &Path) -> Result<()> {
    storage_layout(config_root).map(|_| ())
}

pub(super) fn lock_project_home(config_root: &Path) -> Result<ProjectLock> {
    let StorageLayout {
        old_home,
        old_state,
        home,
        state,
        has_old_home,
        has_old_state,
    } = storage_layout(config_root)?;
    prepare_storage_parent(config_root)?;
    // Lock the old state and home before renaming their directories.
    let current = if has_old_state {
        storage_lock(&old_state)?
    } else {
        create_runtime_directory(&state)?;
        storage_lock(&state)?
    };
    let legacy = if has_old_home {
        Some(storage_lock(&old_home)?)
    } else {
        None
    };
    if has_old_state {
        fs::rename(&old_state, &state).map_err(|error| {
            err(
                15,
                format!(
                    "Cannot move {} to {}: {error}",
                    old_state.display(),
                    state.display()
                ),
            )
        })?;
    }
    if has_old_home {
        fs::rename(&old_home, &home).map_err(|error| {
            err(
                15,
                format!(
                    "Cannot move {} to {}: {error}",
                    old_home.display(),
                    home.display()
                ),
            )
        })?;
    } else {
        create_runtime_directory(&home)?;
    }
    rebase_storage_records(config_root)?;
    Ok(ProjectLock {
        _current: current,
        _legacy: legacy,
    })
}

pub(super) fn migrate_ownership_records(root: &Path) -> Result<()> {
    let move_record = |source: &Path, destination: &Path| -> Result<()> {
        crate::workspace::validate_parent(source, root)?;
        crate::workspace::validate_parent(destination, root)?;
        match fs::symlink_metadata(source) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => {
                return Err(err(
                    15,
                    format!("Unsafe ownership record {}", source.display()),
                ))
            }
            Err(error) => {
                return Err(err(
                    15,
                    format!("Cannot inspect {}: {error}", source.display()),
                ))
            }
        }
        if fs::symlink_metadata(destination).is_ok_and(|metadata| !metadata.is_file()) {
            return Err(err(
                15,
                format!("Unsafe ownership record {}", destination.display()),
            ));
        }
        if destination.exists() {
            if fs::read(source).ok() != fs::read(destination).ok() {
                return Err(err(
                    15,
                    format!(
                        "Conflicting ownership records {} and {}. Review them before applying.",
                        source.display(),
                        destination.display()
                    ),
                ));
            }
            fs::remove_file(source).map_err(|error| err(15, error.to_string()))?;
        } else {
            fs::rename(source, destination)
                .map_err(|error| err(15, format!("Cannot move {}: {error}", source.display())))?;
        }
        Ok(())
    };
    move_record(
        &root.join(".agentenv/.homedirs/.git-exclusions.json"),
        &root.join(".agentenv/.states/.git-exclusions.json"),
    )?;
    for agent in ["codex", "claude"] {
        let destination = agent_state(agent, root);
        create_runtime_directory(&destination)?;
        for name in [
            "plugins.json",
            "marketplaces.json",
            "marketplace-intent.json",
        ] {
            move_record(
                &agent_home(agent, root).join(".agentenv").join(name),
                &destination.join(name),
            )?;
        }
    }
    Ok(())
}

/// Move legacy project storage and ownership records without applying project settings.
pub fn migrate_project_storage(root: &Path) -> Result<()> {
    let root = canonical(root)?;
    let _guard = lock_project_home(&root)?;
    migrate_ownership_records(&root)?;
    crate::workspace::exclude_agent_homes(&root)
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

pub fn ensure_home(agent: &str, config_root: &Path) -> Result<PathBuf> {
    let config_root = canonical(config_root)?;
    prepare_runtime_directory(&config_root)?;
    crate::workspace::exclude_agent_homes(&config_root)?;
    let path = agent_home(agent, &config_root);
    create_runtime_directory(&path)?;
    Ok(path)
}

pub fn claude_settings_clean(root: &Path) -> bool {
    let path = root.join(".claude");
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
        let home = config.root.join(".claude");
        fs::create_dir_all(home.join(".agentenv")).unwrap();
        fs::write(home.join(".agentenv/default-settings-keys.json"), "[]").unwrap();
        fs::write(
            home.join("settings.json"),
            r#"{"theme":"dark","cleanupPeriodDays":30}"#,
        )
        .unwrap();
        assert!(claude_settings_clean(&config.root));

        fs::write(
            home.join("settings.json"),
            r#"{"theme":"dark","unknownSetting":true}"#,
        )
        .unwrap();
        assert!(claude_settings_clean(&config.root));

        fs::write(home.join("settings.json"), r#"{"theme":"sepia"}"#).unwrap();
        assert!(claude_settings_clean(&config.root));

        fs::write(home.join("settings.json"), "{").unwrap();
        assert!(!claude_settings_clean(&config.root));
    }
}
