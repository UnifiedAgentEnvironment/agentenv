use super::home::agent_home;
use super::marketplaces::{applies, atomic_json};
use super::native_rules::{self, OwnedPermissions};
use crate::command_rules::CommandRule;
use crate::config::{canonical, marketplace_source, read_agent_file, Config, MarketplaceType};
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

fn merge_json(
    destination: &Path,
    sources: &[(PathBuf, String)],
    key_marker: &Path,
    rules: &[CommandRule],
) -> Result<()> {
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
    let mut current: Value = if destination.exists() {
        serde_json::from_slice(&fs::read(destination).map_err(|e| err(11, e.to_string()))?)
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
            } else {
                write_settings(
                    destination,
                    &serde_json::to_vec_pretty(&before).expect("JSON value"),
                )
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

pub(super) fn sync_defaults(
    agent: &str,
    repository: &Path,
    config: &Config,
    rules: &[CommandRule],
) -> Result<Vec<String>> {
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
    for entry in config
        .manifest
        .marketplaces
        .iter()
        .filter(|entry| entry.agentenv && applies(&entry.agents, agent))
    {
        let staging = if entry.source_type == MarketplaceType::Local {
            None
        } else {
            Some(profiles::git_root(entry)?)
        };
        let root = if let Some(staging) = &staging {
            canonical(staging.path())?
        } else {
            canonical(Path::new(&marketplace_source(config, entry)?))?
        };
        if let Some((path, source)) = read_agent_file(&root, agent_id, filename)? {
            sources.push((path, expanded(&source, config, repository)));
            changes.push(format!(
                "Applied {agent_id} defaults from Marketplace '{}' to {}",
                entry.source,
                destination.display()
            ));
        }
    }
    if let Some((path, source)) = read_agent_file(&config.root, agent_id, filename)? {
        changes.push(format!(
            "Applied {agent_id} project settings from {} to {}",
            path.display(),
            destination.display()
        ));
        sources.push((path, expanded(&source, config, repository)));
    }
    if agent == "claude" {
        let key_marker = home.join(".agentenv/default-settings-keys.json");
        if !sources.is_empty()
            || !rules.is_empty()
            || native_rules::has_marker(&native_rules::claude_marker(&home))?
        {
            merge_json(&destination, &sources, &key_marker, rules)?;
        }
    } else {
        if !sources.is_empty() {
            merge_toml(&destination, &sources)?;
        }
        native_rules::sync_codex(&home, rules)?;
    }
    Ok(changes)
}

pub(super) fn allowed_claude_keys(home: &Path) -> Option<BTreeSet<String>> {
    let marker = home.join(".agentenv/default-settings-keys.json");
    regular_destination(&marker).ok()?;
    let mut keys: BTreeSet<String> = if marker.exists() {
        serde_json::from_slice(&fs::read(marker).ok()?).ok()?
    } else {
        BTreeSet::new()
    };
    let command_marker = native_rules::claude_marker(home);
    let owned: OwnedPermissions = native_rules::read_owned(&command_marker).ok()?;
    if !owned.is_empty() || native_rules::has_marker(&command_marker).ok()? {
        keys.insert("permissions".into());
    }
    Some(keys)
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
}
