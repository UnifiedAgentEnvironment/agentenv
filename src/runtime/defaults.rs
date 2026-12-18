use super::home::agent_home;
use super::marketplaces::atomic_json;
use super::native_rules::{self, OwnedPermissions};
use crate::command_rules::{self, CommandRule};
use crate::config::{read_agent_file, Config};
use crate::workspace::Workspace;
use crate::{err, profiles, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item};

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

fn expanded(text: &str, config: &Config, repository: &Path) -> String {
    // Both placeholders occur inside quoted TOML/JSON strings. Escape path separators
    // so the resulting file remains valid on Windows as well.
    let path = |value: &Path| {
        let quoted =
            serde_json::to_string(value.to_string_lossy().as_ref()).expect("path is serializable");
        quoted[1..quoted.len() - 1].to_owned()
    };
    text.replace("<PROJECT CONFIG DIR>", &path(&config.root))
        .replace("<PROJECT REPOSITORY DIR>", &path(repository))
}

fn expanded_settings(
    text: &str,
    agent: &str,
    config: &Config,
    repository: &Path,
) -> Result<String> {
    let expanded_text = expanded(text, config, repository);
    if agent != "codex" || expanded_text.parse::<DocumentMut>().is_ok() {
        return Ok(expanded_text);
    }
    // A single repository resolves both placeholders to the same table key.
    // Merge those tables before expanding string values.
    fn overlay(current: &mut Item, incoming: &Item) {
        match (current.as_table_like_mut(), incoming.as_table_like()) {
            (Some(current), Some(incoming)) => {
                for (key, value) in incoming.iter() {
                    if let Some(existing) = current.get_mut(key) {
                        overlay(existing, value);
                    } else {
                        current.insert(key, value.clone());
                    }
                }
            }
            _ => *current = incoming.clone(),
        }
    }
    fn expand_keys(item: &mut Item, config: &Config, repository: &Path) {
        let Some(table) = item.as_table_like_mut() else {
            return;
        };
        let keys = table
            .iter()
            .map(|(key, _)| key.to_owned())
            .collect::<Vec<_>>();
        for key in keys {
            let Some(mut value) = table.remove(&key) else {
                continue;
            };
            expand_keys(&mut value, config, repository);
            let name = key
                .replace("<PROJECT CONFIG DIR>", &config.root.to_string_lossy())
                .replace("<PROJECT REPOSITORY DIR>", &repository.to_string_lossy());
            if let Some(existing) = table.get_mut(&name) {
                overlay(existing, &value);
            } else {
                table.insert(&name, value);
            }
        }
    }
    let mut document = text
        .parse::<DocumentMut>()
        .map_err(|e| err(11, format!("Invalid Codex settings: {e}")))?;
    expand_keys(document.as_item_mut(), config, repository);
    Ok(expanded(&document.to_string(), config, repository))
}

struct JsonPlan {
    original_bytes: Option<Vec<u8>>,
    before: Value,
    current: Value,
    prior: OwnedPermissions,
    owned: OwnedPermissions,
    keys: BTreeSet<String>,
}

fn plan_json(
    destination: &Path,
    sources: &[(PathBuf, String)],
    key_marker: &Path,
    rules: &[CommandRule],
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
        let incoming: Value = serde_json::from_str(text)
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
        let object = incoming
            .as_object()
            .ok_or_else(|| err(11, format!("{} must contain a JSON object", path.display())))?;
        keys.extend(object.keys().cloned());
        overlay(&mut current, incoming);
    }
    let owned = native_rules::add_claude(&mut current, rules, native_rules::claude_tool())?;
    if sources.is_empty() {
        native_rules::preserve_permission_order(&before, &mut current);
    }
    Ok(JsonPlan {
        original_bytes,
        before,
        current,
        prior,
        owned,
        keys,
    })
}

fn merge_json(
    destination: &Path,
    sources: &[(PathBuf, String)],
    key_marker: &Path,
    rules: &[CommandRule],
) -> Result<()> {
    let JsonPlan {
        original_bytes,
        before,
        current,
        prior,
        owned,
        keys,
    } = plan_json(destination, sources, key_marker, rules)?;
    let marker = native_rules::claude_marker(destination.parent().expect("Claude home"));
    if current != before {
        write_settings(
            destination,
            &serde_json::to_vec_pretty(&current).map_err(|e| err(11, e.to_string()))?,
        )?;
    }
    if owned != prior || (!rules.is_empty() && !marker.exists()) {
        if let Err(error) = native_rules::write_owned(&marker, &owned) {
            let rollback = if before == current {
                Ok(())
            } else if let Some(bytes) = original_bytes {
                write_settings(destination, &bytes)
            } else {
                fs::remove_file(destination)
                    .map_err(|e| err(11, format!("Cannot remove {}: {e}", destination.display())))
            };
            return Err(if let Err(rollback_error) = rollback {
                err(
                    11,
                    format!(
                        "{}; rollback failed: {}",
                        error.message, rollback_error.message
                    ),
                )
            } else {
                error
            });
        }
    }
    if !sources.is_empty() && (!keys.is_empty() || key_marker.exists()) {
        regular_destination(key_marker)?;
        atomic_json(key_marker, &keys)?;
    }
    Ok(())
}

fn merge_toml(destination: &Path, sources: &[(PathBuf, String)]) -> Result<()> {
    fn overlay(current: &mut Item, incoming: &Item) {
        match (current.as_table_like_mut(), incoming.as_table_like()) {
            (Some(current), Some(incoming)) => {
                for (key, value) in incoming.iter() {
                    if let Some(existing) = current.get_mut(key) {
                        overlay(existing, value);
                    } else {
                        current.insert(key, value.clone());
                    }
                }
            }
            _ => *current = incoming.clone(),
        }
    }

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
        overlay(current.as_item_mut(), incoming.as_item());
    }
    let merged = current.to_string();
    if merged != original || !destination.exists() {
        write_settings(destination, merged.as_bytes())?;
    }
    Ok(())
}

fn settings_filename(agent_id: &str) -> &'static str {
    if agent_id == "claude-code" {
        "settings.json"
    } else {
        "config.toml"
    }
}

pub fn preview_project_settings(config: &Config) -> Result<Vec<String>> {
    let mut changes = Vec::new();
    for agent_id in &config.manifest.agents {
        if let Some((path, _)) =
            read_agent_file(&config.root, agent_id, settings_filename(agent_id))?
        {
            changes.push(format!(
                "Would merge {agent_id} project settings from {}",
                path.display()
            ));
        }
    }
    Ok(changes)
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
    let home = agent_home(agent, &config.root);
    let destination = home.join(filename);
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
        sources.push((
            label,
            expanded_settings(text, agent_id, config, repository)?,
        ));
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
        sources.push((
            path,
            expanded_settings(&source, agent_id, config, repository)?,
        ));
    }
    Ok(NativeDefaults { sources, changes })
}

pub(super) fn sync_defaults(
    agent: &str,
    repository: &Path,
    config: &Config,
    rules: &[CommandRule],
    active: &[profiles::ActiveProfile],
) -> Result<Vec<String>> {
    let NativeDefaults { sources, changes } = collect_defaults(agent, repository, config, active)?;
    let home = agent_home(agent, &config.root);
    let destination = home.join(settings_filename(if agent == "claude" {
        "claude-code"
    } else {
        "codex"
    }));
    if agent == "claude" {
        let key_marker = home.join(".agentenv/default-settings-keys.json");
        if !sources.is_empty()
            || !rules.is_empty()
            || native_rules::has_marker(&native_rules::claude_marker(&home))?
        {
            merge_json(&destination, &sources, &key_marker, rules)?;
        }
    } else {
        native_rules::plan_codex(&home, rules)?;
        if !sources.is_empty() {
            merge_toml(&destination, &sources)?;
        }
        native_rules::sync_codex(&home, rules)?;
    }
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
            collect_defaults(native, repository, config, &workspace.active_profiles)?
                .changes
                .into_iter()
                .filter(|message| message.starts_with("Skipped ")),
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
        let home = agent_home(native, &config.root);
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

/// Check rendered output and ownership without contacting native agents.
pub fn command_rules_current(agent: &str, config: &Config, rules: &[CommandRule]) -> Result<bool> {
    let native = if agent == "claude-code" {
        "claude"
    } else {
        "codex"
    };
    let home = agent_home(native, &config.root);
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
    #[test]
    fn single_repository_expands_and_merges_project_tables() {
        let root = tempfile::tempdir().unwrap();
        let root = crate::config::canonical(root.path()).unwrap();
        let manifest = "apiVersion: uae@v2\nid: demo\nname: Demo\nprojectLayout: single\nagents: [codex]\nmarketplaces: []\nproject:\n  specification: {type: openspec, path: openspec}\n  paths: []\n";
        let config = crate::config::validate_text(&root, manifest).unwrap();
        let source = "[projects.\"<PROJECT CONFIG DIR>\"]\ntrust_level = 'trusted'\n[projects.\"<PROJECT REPOSITORY DIR>\"]\nother = true\n";
        let text = expanded_settings(source, "codex", &config, &root).unwrap();
        let document: DocumentMut = text.parse().unwrap();
        let project = &document["projects"][root.to_str().unwrap()];
        assert_eq!(project["trust_level"].as_str(), Some("trusted"));
        assert_eq!(project["other"].as_bool(), Some(true));
    }
}
