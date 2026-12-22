use super::home::{agent_home, agent_state};
use super::native_rules::{self, OwnedPermissions};
use crate::command_rules::{self, CommandRule};
use crate::config::{read_agent_file, Config};
use crate::hook_settings::{self, Groups};
use crate::workspace::Workspace;
use crate::{err, profiles, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item};

fn project_dir(agent: &str, repository: &Path) -> PathBuf {
    repository.join(if agent == "claude" {
        ".claude"
    } else {
        ".codex"
    })
}

fn ensure_project_dir(agent: &str, repository: &Path) -> Result<PathBuf> {
    let directory = project_dir(agent, repository);
    crate::workspace::validate_parent(&directory.join("settings"), repository)?;
    if !directory.exists() {
        fs::create_dir(&directory).map_err(|error| {
            err(
                11,
                format!("Cannot create {}: {error}", directory.display()),
            )
        })?;
    }
    Ok(directory)
}

pub(super) fn regular_destination(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.is_file() || metadata.file_type().is_symlink() {
                return Err(err(
                    11,
                    format!("{} must be a regular file", path.display()),
                ));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(err(
                11,
                format!("Cannot inspect {}: {error}", path.display()),
            ))
        }
    }
    Ok(())
}

pub(super) fn write_settings(path: &Path, bytes: &[u8]) -> Result<()> {
    regular_destination(path)?;
    let parent = path.parent().expect("agent home path");
    let mut staged = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| err(11, format!("Cannot stage {}: {e}", path.display())))?;
    staged
        .write_all(bytes)
        .map_err(|e| err(11, format!("Cannot stage {}: {e}", path.display())))?;
    staged
        .persist(path)
        .map_err(|e| err(11, format!("Cannot write {}: {}", path.display(), e.error)))?;
    Ok(())
}

struct JsonPlan {
    before: Value,
    current: Value,
    prior: OwnedPermissions,
    owned: OwnedPermissions,
    keys: BTreeSet<String>,
    hook_prior: Groups,
    hook_owned: Groups,
}

fn plan_json(
    destination: &Path,
    sources: &[(PathBuf, String)],
    key_marker: &Path,
    rules: &[CommandRule],
) -> Result<JsonPlan> {
    plan_json_with_hooks(destination, sources, key_marker, rules, None)
}

fn hook_marker(home: &Path) -> PathBuf {
    home.join(".agentenv/hooks.json")
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct ClaudeHookState {
    owned: Groups,
    expected: Option<Value>,
}

fn read_hook_state(home: &Path) -> Result<ClaudeHookState> {
    let path = hook_marker(home);
    if !native_rules::has_marker(&path)? {
        return Ok(ClaudeHookState::default());
    }
    let bytes = fs::read(&path).map_err(|e| err(11, e.to_string()))?;
    // Accept the initial ownership-only format when upgrading a managed home.
    if let Ok(state) = serde_json::from_slice::<ClaudeHookState>(&bytes) {
        return Ok(state);
    }
    let owned = serde_json::from_slice::<Groups>(&bytes)
        .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
    Ok(ClaudeHookState {
        owned,
        expected: None,
    })
}

fn read_hooks(home: &Path) -> Result<Groups> {
    Ok(read_hook_state(home)?.owned)
}

fn hook_snapshot(settings: &Value) -> Value {
    settings
        .get("hooks")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}))
}

fn plan_json_with_hooks(
    destination: &Path,
    sources: &[(PathBuf, String)],
    key_marker: &Path,
    rules: &[CommandRule],
    hooks: Option<&Groups>,
) -> Result<JsonPlan> {
    fn overlay(current: &mut Value, incoming: Value) {
        match (current, incoming) {
            (Value::Object(current), Value::Object(incoming)) => {
                for (key, value) in incoming {
                    overlay(current.entry(key).or_insert(Value::Null), value);
                }
            }
            (current, incoming) => *current = incoming,
        }
    }

    regular_destination(destination)?;
    let original_bytes = if destination.exists() {
        Some(fs::read(destination).map_err(|e| err(11, e.to_string()))?)
    } else {
        None
    };
    let mut current: Value = if let Some(bytes) = &original_bytes {
        serde_json::from_slice(bytes)
            .map_err(|e| err(11, format!("Invalid {}: {e}", destination.display())))?
    } else {
        Value::Object(Default::default())
    };
    current.as_object().ok_or_else(|| {
        err(
            11,
            format!("{} must contain a JSON object", destination.display()),
        )
    })?;
    let before = current.clone();
    let marker = native_rules::claude_marker(destination.parent().expect("Claude home"));
    let prior = native_rules::read_owned(&marker)?;
    native_rules::remove_owned(&mut current, &prior)?;
    let home = destination.parent().expect("Claude home");
    let hook_prior = if hooks.is_some() {
        read_hooks(home)?
    } else {
        Groups::new()
    };
    if hooks.is_some() && !hook_prior.is_empty() {
        (current, _) =
            hook_settings::reconcile_claude(destination, &current, &hook_prior, &Groups::new())?;
    }
    native_rules::has_marker(key_marker)?;
    let mut keys = if key_marker.exists() {
        serde_json::from_slice(&fs::read(key_marker).map_err(|e| err(11, e.to_string()))?)
            .map_err(|e| err(11, format!("Invalid {}: {e}", key_marker.display())))?
    } else {
        current
            .as_object()
            .expect("settings object")
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>()
    };
    for (path, text) in sources {
        let mut incoming: Value = serde_json::from_str(text)
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
        // Claude combines hook groups across settings sources. Retain existing
        // groups when applying a source, while keeping normal precedence for other keys.
        if hooks.is_some() {
            if let Some(incoming_hooks) = incoming.as_object_mut().and_then(|o| o.remove("hooks")) {
                keys.insert("hooks".into());
                let events = incoming_hooks.as_object().ok_or_else(|| {
                    err(11, format!("{}: hooks must be an object", path.display()))
                })?;
                let target = current
                    .as_object_mut()
                    .unwrap()
                    .entry("hooks")
                    .or_insert_with(|| serde_json::json!({}))
                    .as_object_mut()
                    .ok_or_else(|| err(11, "Claude hooks must be an object"))?;
                for (event, groups) in events {
                    let groups = groups.as_array().ok_or_else(|| {
                        err(
                            11,
                            format!("{}: {event} hooks must be an array", path.display()),
                        )
                    })?;
                    let target = target
                        .entry(event.clone())
                        .or_insert_with(|| serde_json::json!([]))
                        .as_array_mut()
                        .ok_or_else(|| err(11, format!("Claude {event} hooks must be an array")))?;
                    for group in groups {
                        if !target.contains(group) {
                            target.push(group.clone());
                        }
                    }
                }
            }
        }
        let object = incoming
            .as_object()
            .ok_or_else(|| err(11, format!("{} must contain a JSON object", path.display())))?;
        keys.extend(object.keys().cloned());
        overlay(&mut current, incoming);
    }
    let owned = native_rules::add_claude(&mut current, rules, native_rules::claude_tool())?;
    let mut hook_owned = Groups::new();
    if let Some(desired) = hooks {
        (current, hook_owned) =
            hook_settings::reconcile_claude(destination, &current, &Groups::new(), desired)?;
    }
    if sources.is_empty() {
        native_rules::preserve_permission_order(&before, &mut current);
    }
    Ok(JsonPlan {
        before,
        current,
        prior,
        owned,
        keys,
        hook_prior,
        hook_owned,
    })
}

#[cfg(test)]
fn merge_json(
    destination: &Path,
    sources: &[(PathBuf, String)],
    key_marker: &Path,
    rules: &[CommandRule],
) -> Result<()> {
    merge_json_with_hooks(destination, sources, key_marker, rules, None).map(|_| ())
}

fn merge_json_with_hooks(
    destination: &Path,
    sources: &[(PathBuf, String)],
    key_marker: &Path,
    rules: &[CommandRule],
    hooks: Option<&Groups>,
) -> Result<bool> {
    let JsonPlan {
        before,
        current,
        prior,
        owned,
        keys,
        hook_prior,
        hook_owned,
    } = plan_json_with_hooks(destination, sources, key_marker, rules, hooks)?;
    let home = destination.parent().expect("Claude home");
    let permission_marker = native_rules::claude_marker(home);
    let hooks_marker = hook_marker(home);
    let mut writes = Vec::new();
    if current != before {
        writes.push((
            destination.to_path_buf(),
            serde_json::to_vec_pretty(&current).map_err(|e| err(11, e.to_string()))?,
        ));
    }
    if owned != prior || (!rules.is_empty() && !permission_marker.exists()) {
        writes.push((
            permission_marker,
            serde_json::to_vec_pretty(&owned).map_err(|e| err(11, e.to_string()))?,
        ));
    }
    if hooks.is_some() {
        let previous = read_hook_state(home)?;
        let next = ClaudeHookState {
            owned: hook_owned,
            expected: Some(hook_snapshot(&current)),
        };
        if previous != next
            && (!hook_prior.is_empty()
                || hooks.is_some_and(|h| !h.is_empty())
                || hooks_marker.exists())
        {
            writes.push((
                hooks_marker,
                serde_json::to_vec_pretty(&next).map_err(|e| err(11, e.to_string()))?,
            ));
        }
    }
    if !sources.is_empty() && (!keys.is_empty() || key_marker.exists()) {
        let bytes = serde_json::to_vec(&keys).map_err(|e| err(11, e.to_string()))?;
        if fs::read(key_marker).ok().as_deref() != Some(bytes.as_slice()) {
            writes.push((key_marker.to_path_buf(), bytes));
        }
    }

    // Snapshot ownership files before any write so a failed update can be retried.
    let mut snapshots = Vec::new();
    for (path, _) in &writes {
        if path != destination {
            native_rules::has_marker(path)?;
        }
        regular_destination(path)?;
        let bytes = if path.exists() {
            Some(
                fs::read(path)
                    .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?,
            )
        } else {
            None
        };
        snapshots.push(bytes);
    }
    for (index, (path, bytes)) in writes.iter().enumerate() {
        let write = || -> Result<()> {
            regular_destination(path)?;
            if fs::read(path).ok() != snapshots[index] {
                return Err(err(
                    11,
                    format!(
                        "{} changed during the update. Review it and retry.",
                        path.display()
                    ),
                ));
            }
            let parent = path.parent().expect("settings parent");
            if !parent.exists() {
                fs::create_dir(parent)
                    .map_err(|e| err(11, format!("Cannot create {}: {e}", parent.display())))?;
            }
            write_settings(path, bytes)
        };
        if let Err(mut error) = write() {
            for previous in (0..index).rev() {
                let (written, expected) = &writes[previous];
                let rollback = if fs::read(written).ok().as_ref() != Some(expected) {
                    Err(err(
                        11,
                        format!("{} changed during rollback", written.display()),
                    ))
                } else if let Some(original) = &snapshots[previous] {
                    write_settings(written, original)
                } else {
                    fs::remove_file(written)
                        .map_err(|e| err(11, format!("Cannot remove {}: {e}", written.display())))
                };
                if let Err(rollback_error) = rollback {
                    error
                        .message
                        .push_str(&format!("; rollback failed: {}", rollback_error.message));
                }
            }
            return Err(error);
        }
    }

    Ok(!writes.is_empty())
}

fn overlay_toml(current: &mut Item, incoming: &Item) {
    match (current.as_table_like_mut(), incoming.as_table_like()) {
        (Some(current), Some(incoming)) => {
            for (key, value) in incoming.iter() {
                if let Some(existing) = current.get_mut(key) {
                    overlay_toml(existing, value);
                } else {
                    current.insert(key, value.clone());
                }
            }
        }
        _ => *current = incoming.clone(),
    }
}

fn plan_toml(destination: &Path, sources: &[(PathBuf, String)]) -> Result<Option<String>> {
    regular_destination(destination)?;
    let original = if destination.exists() {
        fs::read_to_string(destination)
            .map_err(|e| err(11, format!("Cannot read {}: {e}", destination.display())))?
    } else {
        String::new()
    };
    let mut current: DocumentMut = original
        .parse()
        .map_err(|e| err(11, format!("Invalid {}: {e}", destination.display())))?;
    for (path, text) in sources {
        let incoming: DocumentMut = text
            .parse()
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
        overlay_toml(current.as_item_mut(), incoming.as_item());
    }
    let merged = current.to_string();
    Ok((merged != original || !destination.exists()).then_some(merged))
}

fn merge_toml(destination: &Path, sources: &[(PathBuf, String)]) -> Result<bool> {
    if let Some(merged) = plan_toml(destination, sources)? {
        write_settings(destination, merged.as_bytes())?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn overlay_json(current: &mut Value, incoming: Value) {
    match (current, incoming) {
        (Value::Object(current), Value::Object(incoming)) => {
            for (key, value) in incoming {
                overlay_json(current.entry(key).or_insert(Value::Null), value);
            }
        }
        (current, incoming) => *current = incoming,
    }
}

fn merge_migrated_claude(previous: &mut Value, current: Value, path: &Path) -> Result<()> {
    let hooks = previous.get("hooks").cloned();
    overlay_json(previous, current);
    if let Some(hooks) = hooks {
        let events = hooks.as_object().ok_or_else(|| {
            err(
                11,
                format!("Claude hooks in {} must be an object", path.display()),
            )
        })?;
        let target = previous
            .as_object_mut()
            .and_then(|object| {
                object
                    .entry("hooks")
                    .or_insert_with(|| serde_json::json!({}))
                    .as_object_mut()
            })
            .ok_or_else(|| err(11, "Claude hooks must be an object"))?;
        for (event, groups) in events {
            let groups = groups
                .as_array()
                .ok_or_else(|| err(11, format!("Claude {event} hooks must be an array")))?;
            let target = target
                .entry(event.clone())
                .or_insert_with(|| serde_json::json!([]))
                .as_array_mut()
                .ok_or_else(|| err(11, format!("Claude {event} hooks must be an array")))?;
            for group in groups {
                if !target.contains(group) {
                    target.push(group.clone());
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn legacy_settings_present(config: &Config) -> bool {
    [("codex", "config.toml"), ("claude", "settings.json")]
        .iter()
        .any(|(agent, file)| agent_home(agent, &config.root).join(file).exists())
        || native_rules::legacy_codex_rules(&agent_home("codex", &config.root))
            .is_ok_and(|rules| rules.is_some())
        || [
            "command-rules.json",
            "default-settings-keys.json",
            "hooks.json",
        ]
        .iter()
        .any(|name| {
            agent_home("claude", &config.root)
                .join(".agentenv")
                .join(name)
                .exists()
        })
        || config
            .root
            .join(".agentenv/.homedirs/.git-exclusions.json")
            .exists()
        || ["codex", "claude"].iter().any(|agent| {
            let state = agent_home(agent, &config.root).join(".agentenv");
            [
                "plugins.json",
                "marketplaces.json",
                "marketplace-intent.json",
            ]
            .iter()
            .any(|name| state.join(name).exists())
        })
}

fn legacy_settings_preview(config: &Config, repository: &Path) -> Result<Vec<String>> {
    let mut changes = Vec::new();
    for (old, new) in [
        (".agenthome", ".agentenv/.homedirs"),
        (".agentenv-state", ".agentenv/.states"),
        (".agentenv-states", ".agentenv/.states"),
    ] {
        if fs::symlink_metadata(config.root.join(old)).is_ok() {
            changes.push(format!(
                "Would move {} to {}",
                config.root.join(old).display(),
                config.root.join(new).display()
            ));
        }
    }
    for (agent, filename) in [("codex", "config.toml"), ("claude", "settings.json")] {
        let legacy = agent_home(agent, &config.root).join(filename);
        crate::workspace::validate_parent(&legacy, &config.root)?;
        regular_destination(&legacy)?;
        if legacy.exists() {
            changes.push(format!(
                "Would move {} to {} and retain a migration backup",
                legacy.display(),
                project_dir(agent, repository).join(filename).display()
            ));
        }
    }
    let rules = agent_home("codex", &config.root).join("rules/agentenv-managed.rules");
    crate::workspace::validate_parent(&rules, &config.root)?;
    if native_rules::legacy_codex_rules(&agent_home("codex", &config.root))?.is_some() {
        changes.push(format!(
            "Would move {} to the project Codex rules",
            rules.display()
        ));
    }
    let legacy_claude = agent_home("claude", &config.root).join(".agentenv");
    if [
        "command-rules.json",
        "default-settings-keys.json",
        "hooks.json",
    ]
    .iter()
    .any(|name| legacy_claude.join(name).exists())
    {
        changes
            .push("Would move legacy Claude ownership records to the project configuration".into());
    }
    if config
        .root
        .join(".agentenv/.homedirs/.git-exclusions.json")
        .exists()
        || ["codex", "claude"].iter().any(|agent| {
            let state = agent_home(agent, &config.root).join(".agentenv");
            [
                "plugins.json",
                "marketplaces.json",
                "marketplace-intent.json",
            ]
            .iter()
            .any(|name| state.join(name).exists())
        })
    {
        changes.push("Would move legacy AgentEnv ownership records to .agentenv/.states".into());
    }
    Ok(changes)
}

const CODEX_SESSION_KEYS: &[&str] = &[
    "projects",
    "openai_base_url",
    "chatgpt_base_url",
    "apps_mcp_product_sku",
    "model_provider",
    "model_providers",
    "notify",
    "profile",
    "profiles",
    "experimental_realtime_ws_base_url",
    "otel",
];

fn overlay_session_keys(values: &mut DocumentMut, path: &Path, text: &str) -> Result<()> {
    let document = text
        .parse::<DocumentMut>()
        .map_err(|error| err(11, format!("Invalid {}: {error}", path.display())))?;
    for &key in CODEX_SESSION_KEYS {
        if let Some(item) = document.get(key) {
            if let Some(existing) = values.get_mut(key) {
                overlay_toml(existing, item);
            } else {
                values.as_table_mut().insert(key, item.clone());
            }
        }
    }
    Ok(())
}

/// Codex reads these options only from the user or session layer. Supply the
/// configured project values for this invocation without writing its home.
pub(crate) fn codex_session_overrides(
    config: &Config,
    repository: &Path,
    active: &[profiles::ActiveProfile],
) -> Result<Vec<String>> {
    let defaults = collect_defaults("codex", repository, config, active)?;
    let mut values = DocumentMut::new();
    // Preserve user-layer options from a migrated home only while the backup
    // still matches the record in the private configuration checkout.
    let digest_path = agent_state("codex", &config.root).join("legacy-config.sha256");
    crate::workspace::validate_parent(&digest_path, &config.root)?;
    regular_destination(&digest_path)?;
    if digest_path.exists() {
        let backup = project_dir("codex", repository).join(".agentenv/legacy-config.toml");
        crate::workspace::validate_parent(&backup, repository)?;
        regular_destination(&backup)?;
        let bytes = fs::read(&backup)
            .map_err(|error| err(11, format!("Cannot read {}: {error}", backup.display())))?;
        let expected =
            fs::read_to_string(&digest_path).map_err(|error| err(11, error.to_string()))?;
        if format!("{:x}", Sha256::digest(&bytes)) != expected {
            return Err(err(11, format!("Migration backup {} changed. Review it and move desired Codex settings to the project template.", backup.display())));
        }
        let text = std::str::from_utf8(&bytes).map_err(|error| err(11, error.to_string()))?;
        overlay_session_keys(&mut values, &backup, text)?;
    }
    for (path, text) in defaults.sources {
        overlay_session_keys(&mut values, &path, &text)?;
    }
    values
        .as_table()
        .iter()
        .map(|(key, item)| {
            let value = item
                .clone()
                .into_value()
                .map_err(|_| err(11, format!("Cannot render Codex setting {key}")))?;
            Ok(format!("{key}={value}"))
        })
        .collect()
}

/// Move the old managed settings into the checkout before reconciling new settings.
/// Keep the original in the project for recovery if an existing file has conflicting values.
pub(crate) fn migrate_legacy_settings(config: &Config, repository: &Path) -> Result<Vec<String>> {
    let mut changes = Vec::new();
    for (agent, filename, backup_name) in [
        ("codex", "config.toml", "legacy-config.toml"),
        ("claude", "settings.json", "legacy-settings.json"),
    ] {
        let legacy_home = agent_home(agent, &config.root);
        let legacy = legacy_home.join(filename);
        crate::workspace::validate_parent(&legacy, &config.root)?;
        regular_destination(&legacy)?;
        if !legacy.exists() {
            continue;
        }
        let bytes = fs::read(&legacy)
            .map_err(|error| err(11, format!("Cannot read {}: {error}", legacy.display())))?;
        let directory = ensure_project_dir(agent, repository)?;
        let state = directory.join(".agentenv");
        crate::workspace::validate_parent(&state.join(backup_name), repository)?;
        if !state.exists() {
            fs::create_dir(&state)
                .map_err(|error| err(11, format!("Cannot create {}: {error}", state.display())))?;
        }
        let backup = state.join(backup_name);
        regular_destination(&backup)?;
        if backup.exists() {
            if fs::read(&backup).map_err(|error| err(11, error.to_string()))? != bytes {
                return Err(err(
                    11,
                    format!(
                        "Existing migration backup {} differs from {}. Review both files.",
                        backup.display(),
                        legacy.display()
                    ),
                ));
            }
        } else {
            write_settings(&backup, &bytes)?;
        }
        if agent == "codex" {
            let digest_path = agent_state("codex", &config.root).join("legacy-config.sha256");
            crate::workspace::validate_parent(&digest_path, &config.root)?;
            regular_destination(&digest_path)?;
            let digest = format!("{:x}", Sha256::digest(&bytes));
            if digest_path.exists()
                && fs::read_to_string(&digest_path).map_err(|error| err(11, error.to_string()))?
                    != digest
            {
                return Err(err(
                    11,
                    format!("Conflicting migration record {}.", digest_path.display()),
                ));
            }
            write_settings(&digest_path, digest.as_bytes())?;
        }
        let destination = directory.join(filename);
        regular_destination(&destination)?;
        if agent == "codex" {
            let legacy_text =
                String::from_utf8(bytes).map_err(|error| err(11, error.to_string()))?;
            let mut sources = vec![(legacy.clone(), legacy_text)];
            if destination.exists() {
                sources.push((
                    destination.clone(),
                    fs::read_to_string(&destination).map_err(|error| err(11, error.to_string()))?,
                ));
            }
            merge_toml(&destination, &sources)?;
        } else {
            let mut previous: Value = serde_json::from_slice(&bytes)
                .map_err(|error| err(11, format!("Invalid {}: {error}", legacy.display())))?;
            let old_hooks = read_hooks(&legacy_home)?;
            if !old_hooks.is_empty() {
                (previous, _) = hook_settings::reconcile_claude(
                    &legacy,
                    &previous,
                    &old_hooks,
                    &Groups::new(),
                )?;
            }
            if !previous.is_object() {
                return Err(err(
                    11,
                    format!("{} must contain a JSON object", legacy.display()),
                ));
            }
            if destination.exists() {
                let current: Value = serde_json::from_slice(
                    &fs::read(&destination).map_err(|error| err(11, error.to_string()))?,
                )
                .map_err(|error| err(11, format!("Invalid {}: {error}", destination.display())))?;
                merge_migrated_claude(&mut previous, current, &legacy)?;
            }
            write_settings(
                &destination,
                &serde_json::to_vec_pretty(&previous)
                    .map_err(|error| err(11, error.to_string()))?,
            )?;
            for name in ["command-rules.json", "default-settings-keys.json"] {
                let source = legacy_home.join(".agentenv").join(name);
                regular_destination(&source)?;
                if source.exists() {
                    let target = state.join(name);
                    regular_destination(&target)?;
                    let data = fs::read(&source).map_err(|error| err(11, error.to_string()))?;
                    if target.exists()
                        && fs::read(&target).map_err(|error| err(11, error.to_string()))? != data
                    {
                        return Err(err(
                            11,
                            format!(
                                "Conflicting ownership records {} and {}",
                                source.display(),
                                target.display()
                            ),
                        ));
                    }
                    if !target.exists() {
                        write_settings(&target, &data)?;
                    }
                }
            }
        }
        fs::remove_file(&legacy).map_err(|error| {
            err(
                11,
                format!("Cannot remove migrated {}: {error}", legacy.display()),
            )
        })?;
        changes.push(format!(
            "Moved {} to {}",
            legacy.display(),
            destination.display()
        ));
        if agent == "claude" {
            for name in [
                "command-rules.json",
                "default-settings-keys.json",
                "hooks.json",
            ] {
                let source = legacy_home.join(".agentenv").join(name);
                regular_destination(&source)?;
                if source.exists() {
                    fs::remove_file(&source).map_err(|error| {
                        err(11, format!("Cannot remove {}: {error}", source.display()))
                    })?;
                }
            }
        }
    }
    // Older homes may contain ownership records even if settings.json is gone.
    let legacy_claude = agent_home("claude", &config.root).join(".agentenv");
    for name in [
        "command-rules.json",
        "default-settings-keys.json",
        "hooks.json",
    ] {
        let source = legacy_claude.join(name);
        crate::workspace::validate_parent(&source, &config.root)?;
        regular_destination(&source)?;
        if !source.exists() {
            continue;
        }
        let directory = ensure_project_dir("claude", repository)?.join(".agentenv");
        crate::workspace::validate_parent(&directory.join(name), repository)?;
        if !directory.exists() {
            fs::create_dir(&directory).map_err(|error| err(11, error.to_string()))?;
        }
        let destination = directory.join(name);
        regular_destination(&destination)?;
        let bytes = fs::read(&source).map_err(|error| err(11, error.to_string()))?;
        if destination.exists() {
            if fs::read(&destination).map_err(|error| err(11, error.to_string()))? != bytes {
                return Err(err(
                    11,
                    format!(
                        "Conflicting ownership records {} and {}",
                        source.display(),
                        destination.display()
                    ),
                ));
            }
        } else {
            write_settings(&destination, &bytes)?;
        }
        fs::remove_file(&source)
            .map_err(|error| err(11, format!("Cannot remove {}: {error}", source.display())))?;
        changes.push(format!(
            "Moved {} to {}",
            source.display(),
            destination.display()
        ));
    }
    let home = agent_home("codex", &config.root);
    crate::workspace::validate_parent(&home.join("rules/agentenv-managed.rules"), &config.root)?;
    if let Some(content) = native_rules::legacy_codex_rules(&home)? {
        let old_path = home.join("rules/agentenv-managed.rules");
        let project = ensure_project_dir("codex", repository)?;
        let target = native_rules::plan_codex(&project, &[])?;
        if target
            .original
            .as_ref()
            .is_some_and(|existing| existing != &content)
        {
            let state = project.join(".agentenv");
            let backup = state.join("legacy-managed.rules");
            crate::workspace::validate_parent(&backup, repository)?;
            if !state.exists() {
                fs::create_dir(&state).map_err(|error| err(11, error.to_string()))?;
            }
            regular_destination(&backup)?;
            if backup.exists() {
                if fs::read(&backup).map_err(|error| err(11, error.to_string()))?
                    != content.as_bytes()
                {
                    return Err(err(
                        11,
                        format!("Conflicting migration backup {}.", backup.display()),
                    ));
                }
            } else {
                write_settings(&backup, content.as_bytes())?;
            }
        } else if target.original.is_none() {
            let directory = project.join("rules");
            if !directory.exists() {
                fs::create_dir(&directory).map_err(|error| err(11, error.to_string()))?;
            }
            write_settings(&target.path, content.as_bytes())?;
        }
        fs::remove_file(&old_path)
            .map_err(|error| err(11, format!("Cannot remove {}: {error}", old_path.display())))?;
        changes.push(format!(
            "Moved managed Codex rules to {}",
            target.path.display()
        ));
    }
    Ok(changes)
}

fn settings_filename(agent_id: &str) -> &'static str {
    if agent_id == "claude-code" {
        "settings.json"
    } else {
        "config.toml"
    }
}

struct NativeDefaults {
    sources: Vec<(PathBuf, String)>,
    changes: Vec<String>,
}

fn collect_defaults(
    agent: &str,
    repository: &Path,
    config: &Config,
    active: &[profiles::ActiveProfile],
) -> Result<NativeDefaults> {
    let agent_id = if agent == "claude" {
        "claude-code"
    } else {
        "codex"
    };
    let filename = settings_filename(agent_id);
    let paths = crate::placeholders::RepositoryPaths::new(&config.root, repository)?;
    let expand = |text: &str| -> Result<String> {
        let bytes = paths.render(Path::new(filename), text.as_bytes())?;
        String::from_utf8(bytes).map_err(|e| err(11, format!("Invalid {filename}: {e}")))
    };
    let destination = project_dir(agent, repository).join(filename);
    let mut sources = Vec::new();
    let mut changes = Vec::new();
    let mut ordered = active.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|p| p.profile.catalog_order);
    for profile in ordered {
        if !profile.profile.agents.is_empty()
            && !profile.profile.agents.iter().any(|a| a == agent_id)
        {
            continue;
        }
        let Some(text) = profile
            .profile
            .agent_files
            .get(agent_id)
            .and_then(|f| f.settings.as_ref())
        else {
            continue;
        };
        if profile.scope != "." {
            let selected_at_root = active.iter().any(|other| {
                other.scope == "."
                    && other.profile.id == profile.profile.id
                    && other.profile.marketplace == profile.profile.marketplace
            });
            if !selected_at_root {
                changes.push(format!(
                    "Skipped {agent_id} settings from profile {} at {}: agent home is shared",
                    profile.profile.id, profile.scope
                ));
            }
            continue;
        }
        let label = PathBuf::from(format!(
            "profile {}@{}/agents/{agent_id}/{filename}",
            profile.profile.id, profile.profile.marketplace
        ));
        sources.push((label, expand(text)?));
        changes.push(format!(
            "Applied {agent_id} settings from profile {} to {}",
            profile.profile.id,
            destination.display()
        ));
    }
    if let Some((path, source)) = read_agent_file(&config.root, agent_id, filename)? {
        changes.push(format!(
            "Applied {agent_id} project settings from {} to {}",
            path.display(),
            destination.display()
        ));
        sources.push((path, expand(&source)?));
    }
    Ok(NativeDefaults { sources, changes })
}

/// Plan native settings using the same expanded sources and merge logic as Apply.
pub fn preview_defaults(workspace: &Workspace, config: &Config) -> Result<Vec<String>> {
    let repository = workspace
        .target_root
        .as_deref()
        .ok_or_else(|| err(11, "Workspace has no target for settings preview."))?;
    let mut changes = legacy_settings_preview(config, repository)?;
    for agent_id in &config.manifest.agents {
        let native = if agent_id == "claude-code" {
            "claude"
        } else {
            "codex"
        };
        if crate::find_executable(native).is_none() {
            continue;
        }
        let defaults = collect_defaults(native, repository, config, &workspace.active_profiles)?;
        changes.extend(
            defaults
                .changes
                .into_iter()
                .filter(|change| change.starts_with("Skipped ")),
        );
        let home = project_dir(native, repository);
        let destination = home.join(settings_filename(agent_id));
        let rules = command_rules::resolve(config, &workspace.active_profiles, agent_id).rules;
        let changed = if native == "claude" {
            let settings = profiles::ai_hook_settings(
                config,
                repository,
                &workspace.active_profiles,
                agent_id,
            )?;
            let desired = hook_settings::groups(settings.as_ref());
            if !defaults.sources.is_empty()
                || !rules.is_empty()
                || native_rules::has_marker(&native_rules::claude_marker(&home))?
                || !desired.is_empty()
                || native_rules::has_marker(&hook_marker(&home))?
            {
                let plan = plan_json_with_hooks(
                    &destination,
                    &defaults.sources,
                    &home.join(".agentenv/default-settings-keys.json"),
                    &rules,
                    Some(&desired),
                )?;
                plan.before != plan.current
            } else {
                false
            }
        } else if defaults.sources.is_empty() {
            false
        } else {
            plan_toml(&destination, &defaults.sources)?.is_some()
        };
        if changed {
            if let Some((source, _)) =
                read_agent_file(&config.root, agent_id, settings_filename(agent_id))?
            {
                changes.push(format!(
                    "Would merge {agent_id} project settings from {}",
                    source.display()
                ));
            } else {
                changes.push(format!(
                    "Would update {agent_id} settings at {}",
                    destination.display()
                ));
            }
        }
    }
    Ok(changes)
}

pub(super) fn sync_defaults(
    agent: &str,
    repository: &Path,
    config: &Config,
    rules: &[CommandRule],
    active: &[profiles::ActiveProfile],
) -> Result<Vec<String>> {
    let NativeDefaults { sources, changes } = collect_defaults(agent, repository, config, active)?;
    let home = ensure_project_dir(agent, repository)?;
    let destination = home.join(settings_filename(if agent == "claude" {
        "claude-code"
    } else {
        "codex"
    }));
    let changed = if agent == "claude" {
        let key_marker = home.join(".agentenv/default-settings-keys.json");
        let settings = profiles::ai_hook_settings(config, repository, active, "claude-code")?;
        let desired = hook_settings::groups(settings.as_ref());
        if !sources.is_empty()
            || !rules.is_empty()
            || native_rules::has_marker(&native_rules::claude_marker(&home))?
            || !desired.is_empty()
            || native_rules::has_marker(&hook_marker(&home))?
        {
            merge_json_with_hooks(&destination, &sources, &key_marker, rules, Some(&desired))?
        } else {
            false
        }
    } else {
        native_rules::plan_codex(&home, rules)?;
        let changed = !sources.is_empty() && merge_toml(&destination, &sources)?;
        native_rules::sync_codex(&home, rules)?;
        changed
    };
    let changes = changes
        .into_iter()
        .filter(|change| changed || change.starts_with("Skipped "))
        .collect();
    Ok(changes)
}

pub(super) fn allowed_claude_keys(home: &Path) -> Option<BTreeSet<String>> {
    let marker = home.join(".agentenv/default-settings-keys.json");
    native_rules::has_marker(&marker).ok()?;
    let keys: BTreeSet<String> = if marker.exists() {
        serde_json::from_slice(&fs::read(marker).ok()?).ok()?
    } else {
        BTreeSet::new()
    };
    let command_marker = native_rules::claude_marker(home);
    native_rules::read_owned(&command_marker).ok()?;
    read_hooks(home).ok()?;
    let mut keys = keys;
    if native_rules::has_marker(&hook_marker(home)).ok()? {
        keys.insert("hooks".into());
    }
    Some(keys)
}

/// Preview the same native reconciliation used by apply without writing agent homes.
pub fn preview_command_rules(workspace: &Workspace, config: &Config) -> Result<Vec<String>> {
    let Some(repository) = workspace.target_root.as_deref() else {
        return Err(err(11, "Workspace has no target for command-rule preview."));
    };
    let mut changes = Vec::new();
    for agent in &config.manifest.agents {
        let native = if agent == "claude-code" {
            "claude"
        } else {
            "codex"
        };
        let resolution = command_rules::resolve(config, &workspace.active_profiles, agent);
        changes.extend(
            resolution
                .activated_at_root
                .into_iter()
                .map(|message| format!("Info: {agent}: {message}")),
        );
        changes.extend(
            resolution
                .skipped
                .into_iter()
                .map(|message| format!("Skipped {agent}: {message}")),
        );
        if crate::find_executable(native).is_none() {
            changes.push(format!(
                "Skipped {agent} command rules: native CLI is unavailable"
            ));
            continue;
        }
        let home = project_dir(native, repository);
        if native == "claude" {
            if resolution.rules.is_empty()
                && !native_rules::has_marker(&native_rules::claude_marker(&home))?
            {
                continue;
            }
            let NativeDefaults { sources, .. } =
                collect_defaults(native, repository, config, &workspace.active_profiles)?;
            let plan = plan_json(
                &home.join("settings.json"),
                &sources,
                &home.join(".agentenv/default-settings-keys.json"),
                &resolution.rules,
            )?;
            let mut candidates = BTreeSet::new();
            for (key, entries) in plan.prior.entries() {
                candidates.extend(entries.iter().map(|entry| (key.to_owned(), entry.clone())));
            }
            for rule in &resolution.rules {
                candidates.insert((
                    native_rules::permission_key(rule.decision).to_owned(),
                    format!(
                        "{}({} *)",
                        native_rules::claude_tool(),
                        rule.normalized().command
                    ),
                ));
            }
            for (key, entry) in candidates {
                let contains = |settings: &Value| {
                    settings["permissions"][&key]
                        .as_array()
                        .is_some_and(|entries| {
                            entries.iter().any(|value| value.as_str() == Some(&entry))
                        })
                };
                match (contains(&plan.before), contains(&plan.current)) {
                    (false, true) => {
                        changes.push(format!("Would add {agent} permissions.{key}: {entry}"))
                    }
                    (true, false) => {
                        changes.push(format!("Would remove {agent} permissions.{key}: {entry}"))
                    }
                    _ => {}
                }
            }
        } else {
            let plan = native_rules::plan_codex(&home, &resolution.rules)?;
            let lines = |text: &str| {
                text.lines()
                    .filter(|line| line.starts_with("prefix_rule("))
                    .map(str::to_owned)
                    .collect::<BTreeSet<_>>()
            };
            let previous = lines(plan.original.as_deref().unwrap_or_default());
            let next = lines(&plan.content);
            changes.extend(
                previous
                    .difference(&next)
                    .map(|line| format!("Would remove {agent} {line}")),
            );
            changes.extend(
                next.difference(&previous)
                    .map(|line| format!("Would add {agent} {line}")),
            );
            if previous == next
                && plan
                    .original
                    .as_ref()
                    .is_some_and(|text| text != &plan.content)
            {
                changes.push(format!("Would rewrite {}", plan.path.display()));
            }
        }
    }
    Ok(changes)
}

fn codex_feature_value(text: &str, path: &Path) -> Result<Option<bool>> {
    let doc = text
        .parse::<DocumentMut>()
        .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
    Ok(doc
        .get("features")
        .and_then(|v| v.get("hooks"))
        .and_then(Item::as_bool))
}

/// Check the effective native feature setting before promising a configured hook.
pub(crate) fn codex_hooks_enabled(
    config: &Config,
    root: &Path,
    active: &[profiles::ActiveProfile],
) -> Result<bool> {
    let settings = profiles::ai_hook_settings(config, root, active, "codex")?;
    if settings.is_none() {
        return Ok(true);
    }
    let states = hook_settings::codex_states(&root.join(".codex/hooks.json"), settings.as_ref())?;
    let mut enabled = true;
    for (path, text) in collect_defaults("codex", root, config, active)?.sources {
        enabled = codex_feature_value(&text, &path)?.unwrap_or(enabled);
        hook_settings::reconcile_codex(&path, &text, &Default::default(), &states)?;
    }
    let project_path = root.join(".codex/config.toml");
    crate::workspace::validate_parent(&project_path, root)?;
    regular_destination(&project_path)?;
    if project_path.exists() {
        let text = fs::read_to_string(&project_path)
            .map_err(|e| err(11, format!("Cannot read {}: {e}", project_path.display())))?;
        enabled = codex_feature_value(&text, &project_path)?.unwrap_or(enabled);
    }
    Ok(enabled)
}

pub(crate) fn validate_hook_launch(
    native: &str,
    args: &[String],
    workspace: &Workspace,
    config: &Config,
) -> Result<()> {
    let Some(root) = workspace.target_root.as_deref() else {
        return Ok(());
    };
    let agent = if native == "claude" {
        "claude-code"
    } else {
        "codex"
    };
    if profiles::ai_hook_settings(config, root, &workspace.active_profiles, agent)?.is_none() {
        return Ok(());
    }
    let blocker = |reason: &str| {
        err(15, format!("{reason} prevents configured {native} hooks from running. Remove the disabling option and retry."))
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let (flag, inline) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(a, b)| (a, Some(b)));
        if flag == "--" {
            break;
        }
        if native == "claude" {
            match flag {
                "--bare" | "--safe-mode" => return Err(blocker(flag)),
                "--setting-sources" => {
                    let sources = inline
                        .or_else(|| iter.next().map(String::as_str))
                        .ok_or_else(|| blocker(flag))?;
                    if sources != "project" {
                        return Err(blocker("--setting-sources must remain project"));
                    }
                }
                "--settings" => {
                    let source = inline
                        .or_else(|| iter.next().map(String::as_str))
                        .ok_or_else(|| blocker(flag))?;
                    let bytes = if source.trim_start().starts_with('{') {
                        source.as_bytes().to_vec()
                    } else {
                        let path = root.join(source);
                        fs::read(&path).map_err(|e| {
                            err(
                                15,
                                format!("Cannot inspect Claude settings {}: {e}", path.display()),
                            )
                        })?
                    };
                    let settings: Value = serde_json::from_slice(&bytes)
                        .map_err(|e| err(15, format!("Invalid Claude --settings: {e}")))?;
                    if settings.get("disableAllHooks").and_then(Value::as_bool) == Some(true) {
                        return Err(blocker("--settings disableAllHooks"));
                    }
                }
                _ => {}
            }
        } else {
            match flag {
                "--disable" => {
                    let feature = inline
                        .or_else(|| iter.next().map(String::as_str))
                        .ok_or_else(|| blocker(flag))?;
                    if matches!(feature, "hooks" | "codex_hooks") {
                        return Err(blocker("--disable hooks"));
                    }
                }
                "-c" | "--config" => {
                    let value = inline
                        .or_else(|| iter.next().map(String::as_str))
                        .ok_or_else(|| blocker(flag))?;
                    if value
                        .parse::<DocumentMut>()
                        .ok()
                        .and_then(|d| d.get("features")?.get("hooks")?.as_bool())
                        == Some(false)
                    {
                        return Err(blocker("features.hooks=false"));
                    }
                    if value
                        .parse::<DocumentMut>()
                        .ok()
                        .is_some_and(|d| d.get("hooks").and_then(|v| v.get("state")).is_some())
                    {
                        return Err(blocker("overriding hooks.state"));
                    }
                }
                _ => {}
            }
        }
    }
    if native == "claude"
        && std::env::var("CLAUDE_CODE_SIMPLE")
            .is_ok_and(|v| !v.is_empty() && v != "0" && v != "false")
    {
        return Err(blocker("CLAUDE_CODE_SIMPLE"));
    }
    if native == "codex" && !codex_hooks_enabled(config, root, &workspace.active_profiles)? {
        return Err(blocker("features.hooks=false"));
    }
    Ok(())
}

/// Validate both the project selections and the managed Claude settings before checkout writes.
pub(crate) fn preflight_hooks(
    config: &Config,
    root: &Path,
    active: &[profiles::ActiveProfile],
) -> Result<()> {
    if config.manifest.agents.iter().any(|a| a == "codex")
        && crate::find_executable("codex").is_some()
        && !codex_hooks_enabled(config, root, active)?
    {
        return Err(err(11, "Codex features.hooks=false prevents configured hooks from running. Enable hooks before applying."));
    }
    let home = project_dir("claude", root);
    if config.manifest.agents.iter().any(|a| a == "claude-code")
        && crate::find_executable("claude").is_some()
    {
        let settings = profiles::ai_hook_settings(config, root, active, "claude-code")?;
        let desired = hook_settings::groups(settings.as_ref());
        crate::workspace::validate_parent(&home.join(".agentenv/hooks.json"), root)?;
        if !desired.is_empty() || native_rules::has_marker(&hook_marker(&home))? {
            let NativeDefaults { sources, .. } = collect_defaults("claude", root, config, active)?;
            let rules = command_rules::resolve(config, active, "claude-code").rules;
            plan_json_with_hooks(
                &home.join("settings.json"),
                &sources,
                &home.join(".agentenv/default-settings-keys.json"),
                &rules,
                Some(&desired),
            )?;
        }
    } else if !config.manifest.agents.iter().any(|a| a == "claude-code") {
        claude_cleanup_plan(root)?;
    }
    Ok(())
}

fn claude_cleanup_plan(root: &Path) -> Result<Option<(PathBuf, Vec<u8>, Value)>> {
    let home = project_dir("claude", root);
    let marker = hook_marker(&home);
    crate::workspace::validate_parent(&marker, root)?;
    let prior = read_hooks(&home)?;
    if prior.is_empty() {
        return Ok(None);
    }
    let path = home.join("settings.json");
    regular_destination(&path)?;
    let bytes =
        fs::read(&path).map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?;
    let original = serde_json::from_slice(&bytes)
        .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
    let (next, _) = hook_settings::reconcile_claude(&path, &original, &prior, &Groups::new())?;
    Ok(Some((path, bytes, next)))
}

pub(crate) fn cleanup_claude_hooks(root: &Path) -> Result<()> {
    let Some((path, original, next)) = claude_cleanup_plan(root)? else {
        return Ok(());
    };
    let marker = hook_marker(path.parent().unwrap());
    write_settings(
        &path,
        &serde_json::to_vec_pretty(&next).map_err(|e| err(11, e.to_string()))?,
    )?;
    let state = ClaudeHookState {
        owned: Groups::new(),
        expected: Some(hook_snapshot(&next)),
    };
    if let Err(error) = write_settings(
        &marker,
        &serde_json::to_vec_pretty(&state).map_err(|e| err(11, e.to_string()))?,
    ) {
        write_settings(&path, &original)?;
        return Err(error);
    }
    Ok(())
}

fn claude_hook_plan(workspace: &Workspace, config: &Config) -> Result<(bool, PathBuf)> {
    let Some(root) = workspace.target_root.as_deref() else {
        return Ok((false, PathBuf::new()));
    };
    let settings =
        profiles::ai_hook_settings(config, root, &workspace.active_profiles, "claude-code")?;
    let desired = hook_settings::groups(settings.as_ref());
    let home = project_dir("claude", root);
    let path = home.join("settings.json");
    regular_destination(&path)?;
    let original: Value = if path.exists() {
        serde_json::from_slice(&fs::read(&path).map_err(|e| err(11, e.to_string()))?)
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?
    } else {
        serde_json::json!({})
    };
    let state = read_hook_state(&home)?;
    let (next, owned) = hook_settings::reconcile_claude(&path, &original, &state.owned, &desired)?;
    let current = original == next
        && state.owned == owned
        && (state
            .expected
            .as_ref()
            .map_or(desired.is_empty(), |expected| {
                *expected == hook_snapshot(&original)
            }))
        && (desired.is_empty() || native_rules::has_marker(&hook_marker(&home))?);
    Ok((current, path))
}

/// Check the managed Claude home against the current project selection.
pub fn claude_hooks_current(workspace: &Workspace, config: &Config) -> Result<bool> {
    Ok(claude_hook_plan(workspace, config)?.0)
}

pub fn preview_hooks(workspace: &Workspace, config: &Config) -> Result<Vec<String>> {
    if !config.manifest.agents.iter().any(|a| a == "claude-code")
        || crate::find_executable("claude").is_none()
    {
        return Ok(Vec::new());
    }
    let (current, path) = claude_hook_plan(workspace, config)?;
    Ok(if current {
        Vec::new()
    } else {
        vec![format!("Would update Claude hooks in {}", path.display())]
    })
}

/// Supply only verified generated hook states to Codex's session configuration.
/// Codex merges this table with the user and profile layers.
pub(crate) fn codex_hook_override(
    workspace: &Workspace,
    config: &Config,
) -> Result<Option<String>> {
    let Some(root) = workspace.target_root.as_deref() else {
        return Ok(None);
    };
    let settings = profiles::ai_hook_settings(config, root, &workspace.active_profiles, "codex")?;
    let desired = hook_settings::codex_states(&root.join(".codex/hooks.json"), settings.as_ref())?;
    if desired.is_empty() {
        return Ok(None);
    }
    let path = project_dir("codex", root).join("config.toml");
    regular_destination(&path)?;
    if path.exists() {
        let original = fs::read_to_string(&path)
            .map_err(|e| err(11, format!("Cannot read {}: {e}", path.display())))?;
        hook_settings::reconcile_codex(&path, &original, &Default::default(), &desired)?;
    }
    // A dotted CLI key splits dots in native paths. An inline table preserves
    // the complete hook key while Codex merges the table with existing state.
    let entries = desired
        .iter()
        .map(|(key, hash)| {
            format!(
                "{} = {{ enabled = true, trusted_hash = {} }}",
                serde_json::to_string(key).expect("key is serializable"),
                serde_json::to_string(hash).expect("hash is serializable")
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    Ok(Some(format!("hooks.state={{ {entries} }}")))
}

/// Check rendered output and ownership without contacting native agents.
pub fn command_rules_current(agent: &str, root: &Path, rules: &[CommandRule]) -> Result<bool> {
    let native = if agent == "claude-code" {
        "claude"
    } else {
        "codex"
    };
    let home = project_dir(native, root);
    if native == "claude" {
        let marker = native_rules::claude_marker(&home);
        let plan = plan_json(
            &home.join("settings.json"),
            &[],
            &home.join(".agentenv/default-settings-keys.json"),
            rules,
        )?;
        Ok(plan.before == plan.current
            && plan.prior == plan.owned
            && (rules.is_empty() || native_rules::has_marker(&marker)?))
    } else {
        let plan = native_rules::plan_codex(&home, rules)?;
        Ok(plan.original.as_deref() == Some(&plan.content)
            || (plan.original.is_none() && rules.is_empty()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_rules::Decision;
    use serde_json::json;

    fn rule(command: &str, decision: Decision) -> CommandRule {
        CommandRule {
            command: command.into(),
            decision,
            agents: None,
            justification: None,
        }
    }

    fn settings(home: &Path) -> Value {
        serde_json::from_slice(&fs::read(home.join("settings.json")).unwrap()).unwrap()
    }

    #[test]
    fn native_claude_defaults_and_selected_hooks_merge_without_duplicates() {
        let home = tempfile::tempdir().unwrap();
        let destination = home.path().join("settings.json");
        let marker = home.path().join(".agentenv/default-settings-keys.json");
        let personal =
            json!({"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"personal"}]}]}});
        fs::write(&destination, serde_json::to_vec(&personal).unwrap()).unwrap();
        let source = json!({"theme":"dark","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"source"}]}]}});
        let sources = vec![(PathBuf::from("settings.json"), source.to_string())];
        let desired = hook_settings::groups(Some(
            &json!({"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"managed"}]}]}}),
        ));
        merge_json_with_hooks(&destination, &sources, &marker, &[], Some(&desired)).unwrap();
        let first = settings(home.path());
        assert_eq!(first["hooks"]["SessionStart"].as_array().unwrap().len(), 3);
        assert!(fs::read_to_string(&marker).unwrap().contains("hooks"));
        merge_json_with_hooks(&destination, &sources, &marker, &[], Some(&desired)).unwrap();
        assert_eq!(settings(home.path()), first);
        merge_json_with_hooks(&destination, &sources, &marker, &[], Some(&Groups::new())).unwrap();
        let removed = settings(home.path());
        assert_eq!(
            removed["hooks"]["SessionStart"][0],
            personal["hooks"]["SessionStart"][0]
        );
        assert_eq!(
            removed["hooks"]["SessionStart"][1],
            source["hooks"]["SessionStart"][0]
        );
        let blocked = vec![(
            PathBuf::from("disabled.json"),
            json!({"disableAllHooks":true}).to_string(),
        )];
        assert!(
            merge_json_with_hooks(&destination, &blocked, &marker, &[], Some(&desired)).is_err()
        );
        assert_eq!(settings(home.path()), removed);
    }

    #[test]
    fn reconciles_only_owned_permissions_and_preserves_native_collisions() {
        let home = tempfile::tempdir().unwrap();
        let destination = home.path().join("settings.json");
        let marker = home.path().join(".agentenv/default-settings-keys.json");
        let tool = native_rules::claude_tool();
        fs::write(
            &destination,
            serde_json::to_vec(&json!({
                "theme": "dark",
                "permissions": {"allow": [format!("{tool}(git add *)")], "deny": ["Read(secret)"]}
            }))
            .unwrap(),
        )
        .unwrap();
        let rules = [
            rule("git add *", Decision::Allow),
            rule("git push", Decision::Deny),
            rule("cargo test", Decision::Ask),
        ];
        merge_json(&destination, &[], &marker, &rules).unwrap();
        let first = settings(home.path());
        assert_eq!(
            first["permissions"]["allow"],
            json!([format!("{tool}(git add *)")])
        );
        assert_eq!(
            first["permissions"]["deny"],
            json!(["Read(secret)", format!("{tool}(git push *)")])
        );
        assert_eq!(
            first["permissions"]["ask"],
            json!([format!("{tool}(cargo test *)")])
        );
        merge_json(&destination, &[], &marker, &rules).unwrap();
        assert_eq!(settings(home.path()), first);

        let native =
            json!({"permissions": {"deny": [format!("{tool}(git push *)"), "Write(secret)"]}});
        merge_json(
            &destination,
            &[(PathBuf::from("native.json"), native.to_string())],
            &marker,
            &rules,
        )
        .unwrap();
        merge_json(&destination, &[], &marker, &[]).unwrap();
        let final_settings = settings(home.path());
        assert_eq!(final_settings["theme"], "dark");
        assert_eq!(
            final_settings["permissions"]["allow"],
            json!([format!("{tool}(git add *)")])
        );
        assert_eq!(
            final_settings["permissions"]["deny"],
            json!([format!("{tool}(git push *)"), "Write(secret)"])
        );
        assert!(final_settings["permissions"].get("ask").is_none());
    }

    #[test]
    fn invalid_inputs_leave_settings_and_state_unchanged() {
        let home = tempfile::tempdir().unwrap();
        let destination = home.path().join("settings.json");
        let marker = home.path().join(".agentenv/default-settings-keys.json");
        let rules = [rule("git add", Decision::Allow)];
        fs::write(&destination, br#"{"permissions":{"allow":42}}"#).unwrap();
        let original = fs::read(&destination).unwrap();
        assert!(merge_json(&destination, &[], &marker, &rules).is_err());
        assert_eq!(fs::read(&destination).unwrap(), original);
        assert!(!native_rules::claude_marker(home.path()).exists());

        fs::write(&destination, br#"{"theme":"dark"}"#).unwrap();
        fs::create_dir(home.path().join(".agentenv")).unwrap();
        let ownership = native_rules::claude_marker(home.path());
        fs::write(
            &ownership,
            br#"{"allow":["Read(secret)"],"ask":[],"deny":[]}"#,
        )
        .unwrap();
        let original = fs::read(&destination).unwrap();
        let state = fs::read(&ownership).unwrap();
        assert!(merge_json(&destination, &[], &marker, &rules).is_err());
        assert_eq!(fs::read(&destination).unwrap(), original);
        assert_eq!(fs::read(&ownership).unwrap(), state);
    }

    #[test]
    fn invalid_native_overlay_does_not_change_settings() {
        let home = tempfile::tempdir().unwrap();
        let destination = home.path().join("settings.json");
        let marker = home.path().join(".agentenv/default-settings-keys.json");
        fs::write(&destination, br#"{"theme":"dark"}"#).unwrap();
        let original = fs::read(&destination).unwrap();
        assert!(merge_json(
            &destination,
            &[(PathBuf::from("bad.json"), "[]".into())],
            &marker,
            &[rule("git add", Decision::Allow)]
        )
        .is_err());
        assert_eq!(fs::read(&destination).unwrap(), original);
        assert!(!native_rules::claude_marker(home.path()).exists());
    }

    #[cfg(unix)]
    #[test]
    fn ownership_write_failure_restores_original_settings() {
        use std::os::unix::fs::PermissionsExt;

        let home = tempfile::tempdir().unwrap();
        let state = home.path().join(".agentenv");
        fs::create_dir(&state).unwrap();
        fs::set_permissions(&state, fs::Permissions::from_mode(0o555)).unwrap();
        // Privileged test runners may bypass directory permissions.
        if fs::write(state.join("probe"), b"probe").is_ok() {
            fs::set_permissions(&state, fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let destination = home.path().join("settings.json");
        let marker = state.join("default-settings-keys.json");
        let original = b"{ \"theme\": \"dark\" }\n";
        fs::write(&destination, original).unwrap();
        let result = merge_json(
            &destination,
            &[],
            &marker,
            &[rule("git add", Decision::Allow)],
        );
        let restored = fs::read(&destination).unwrap();
        fs::remove_file(&destination).unwrap();
        let missing_result = merge_json(
            &destination,
            &[],
            &marker,
            &[rule("git add", Decision::Allow)],
        );
        let created = destination.exists();
        fs::set_permissions(&state, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err() && missing_result.is_err());
        assert_eq!(restored, original);
        assert!(!created);
    }
}
