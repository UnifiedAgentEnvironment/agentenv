use super::home::agent_home;
use super::marketplaces::{applies, atomic_json};
use crate::config::{canonical, marketplace_source, read_agent_file, Config, MarketplaceType};
use crate::{err, profiles, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item};

fn regular_destination(path: &Path) -> Result<()> {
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

fn write_settings(path: &Path, bytes: &[u8]) -> Result<()> {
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

fn merge_json(destination: &Path, sources: &[(PathBuf, String)], key_marker: &Path) -> Result<()> {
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
    let object = current.as_object().ok_or_else(|| {
        err(
            11,
            format!("{} must contain a JSON object", destination.display()),
        )
    })?;
    let mut keys = if key_marker.exists() {
        serde_json::from_slice(&fs::read(key_marker).map_err(|e| err(11, e.to_string()))?)
            .map_err(|e| err(11, format!("Invalid {}: {e}", key_marker.display())))?
    } else {
        object.keys().cloned().collect::<BTreeSet<_>>()
    };
    let before = current.clone();
    for (path, text) in sources {
        let incoming: Value = serde_json::from_str(text)
            .map_err(|e| err(11, format!("Invalid {}: {e}", path.display())))?;
        let object = incoming
            .as_object()
            .ok_or_else(|| err(11, format!("{} must contain a JSON object", path.display())))?;
        keys.extend(object.keys().cloned());
        overlay(&mut current, incoming);
    }
    if current != before || !destination.exists() {
        write_settings(
            destination,
            &serde_json::to_vec_pretty(&current).map_err(|e| err(11, e.to_string()))?,
        )?;
    }
    if !keys.is_empty() || key_marker.exists() {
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
    if !sources.is_empty() {
        if agent == "claude" {
            let key_marker = home.join(".agentenv/default-settings-keys.json");
            merge_json(&destination, &sources, &key_marker)?;
        } else {
            merge_toml(&destination, &sources)?;
        }
    }
    Ok(changes)
}

pub(super) fn allowed_claude_keys(home: &Path) -> Option<BTreeSet<String>> {
    let marker = home.join(".agentenv/default-settings-keys.json");
    if !marker.exists() {
        return Some(BTreeSet::new());
    }
    serde_json::from_slice(&fs::read(marker).ok()?).ok()
}
