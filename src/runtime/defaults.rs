use super::home::agent_home;
use super::marketplaces::{applies, atomic_json};
use crate::config::{canonical, marketplace_source, Config, MarketplaceType};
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

fn merge_json(destination: &Path, source: &str) -> Result<BTreeSet<String>> {
    regular_destination(destination)?;
    let incoming: Value = serde_json::from_str(source)
        .map_err(|e| err(11, format!("Invalid Marketplace settings JSON: {e}")))?;
    let mut current: Value = if destination.exists() {
        serde_json::from_slice(&fs::read(destination).map_err(|e| err(11, e.to_string()))?)
            .map_err(|e| err(11, format!("Invalid {}: {e}", destination.display())))?
    } else {
        Value::Object(Default::default())
    };
    let keys = incoming
        .as_object()
        .ok_or_else(|| err(11, "Marketplace settings.json must be an object"))?
        .keys()
        .cloned()
        .collect();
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
    if !current.is_object() {
        return Err(err(
            11,
            format!("{} must contain a JSON object", destination.display()),
        ));
    }
    let before = current.clone();
    overlay(&mut current, incoming);
    if current != before || !destination.exists() {
        write_settings(
            destination,
            &serde_json::to_vec_pretty(&current).map_err(|e| err(11, e.to_string()))?,
        )?;
    }
    Ok(keys)
}

fn merge_toml(destination: &Path, source: &str) -> Result<()> {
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
    let incoming: DocumentMut = source
        .parse()
        .map_err(|e| err(11, format!("Invalid Marketplace config.toml: {e}")))?;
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
    overlay(current.as_item_mut(), incoming.as_item());
    let merged = current.to_string();
    if merged != original {
        write_settings(destination, merged.as_bytes())?;
    }
    Ok(())
}

pub(super) fn sync_defaults(
    agent: &str,
    repository: &Path,
    config: &Config,
) -> Result<Vec<String>> {
    let agent_name = if agent == "claude" {
        "claude-code"
    } else {
        "codex"
    };
    let filename = if agent == "claude" {
        "settings.json"
    } else {
        "config.toml"
    };
    let home = agent_home(agent, repository)?;
    let mut changes = Vec::new();
    let key_marker = home.join(".agentenv/default-settings-keys.json");
    let mut keys: BTreeSet<String> = if key_marker.exists() {
        serde_json::from_slice(&fs::read(&key_marker).map_err(|e| err(11, e.to_string()))?)
            .map_err(|e| err(11, format!("Invalid {}: {e}", key_marker.display())))?
    } else {
        BTreeSet::new()
    };
    for entry in config.manifest.marketplaces.iter().filter(|entry| {
        entry.agentenv
            && entry.artefacts.contains(&crate::config::Artefact::Agents)
            && applies(&entry.agents, agent)
    }) {
        let staging = if entry.source_type == MarketplaceType::Local {
            None
        } else {
            Some(profiles::git_root(entry)?)
        };
        let root: PathBuf = if let Some(staging) = &staging {
            canonical(staging.path())?
        } else {
            canonical(Path::new(&marketplace_source(config, entry)?))?
        };
        let source_path = root
            .join(".agentenv/agents")
            .join(agent_name)
            .join(filename);
        if !source_path.exists() {
            continue;
        }
        let metadata = fs::symlink_metadata(&source_path).map_err(|e| err(11, e.to_string()))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || !canonical(&source_path)?.starts_with(&root)
        {
            return Err(err(
                11,
                format!(
                    "Marketplace default {} must be a regular file within the Marketplace",
                    source_path.display()
                ),
            ));
        }
        let source = fs::read_to_string(&source_path)
            .map_err(|e| err(11, format!("Cannot read {}: {e}", source_path.display())))?;
        let source = expanded(&source, config, repository);
        let destination = home.join(filename);
        if agent == "claude" {
            if !key_marker.exists() && destination.exists() {
                let existing: Value = serde_json::from_slice(
                    &fs::read(&destination).map_err(|e| err(11, e.to_string()))?,
                )
                .map_err(|e| err(11, format!("Invalid {}: {e}", destination.display())))?;
                let object = existing.as_object().ok_or_else(|| {
                    err(
                        11,
                        format!("{} must contain a JSON object", destination.display()),
                    )
                })?;
                keys.extend(object.keys().cloned());
            }
            keys.extend(merge_json(&destination, &source)?);
        } else {
            merge_toml(&destination, &source)?;
        }
        changes.push(format!(
            "Applied {agent_name} defaults from Marketplace '{}' to {}",
            entry.source,
            destination.display()
        ));
    }
    if agent == "claude" && (!keys.is_empty() || key_marker.exists()) {
        atomic_json(&key_marker, &keys)?;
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
