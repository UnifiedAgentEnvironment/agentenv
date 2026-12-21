use super::home::{agent_home, ensure_home};
use crate::config::{marketplace_source, Config, Marketplace, MarketplaceType};
use crate::{err, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn applies(scope: &[String], agent: &str) -> bool {
    scope.is_empty()
        || scope.iter().any(|a| {
            a == if agent == "claude" {
                "claude-code"
            } else {
                "codex"
            }
        })
}

pub(super) fn marketplaces<'a>(config: &'a Config, agent: &str) -> Vec<&'a Marketplace> {
    config
        .manifest
        .marketplaces
        .iter()
        .filter(|entry| entry.plugin_enabled())
        .filter(|m| applies(&m.agents, agent))
        .collect()
}

fn marketplace_key(entry: &Marketplace) -> String {
    format!(
        "{:?}|{}|{}|{}",
        entry.source_type,
        entry.source,
        entry.reference.as_deref().unwrap_or(""),
        entry.sparse.as_deref().unwrap_or("")
    )
}

fn refreshable(entry: &Marketplace) -> bool {
    entry.source_type != MarketplaceType::Local
        && entry.reference.is_none()
        && crate::config::git_source(&entry.source)
            .ok()
            .and_then(|source| source.reference)
            .is_none()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct AppliedMarketplace {
    pub(super) key: String,
    pub(super) native_name: String,
}

pub(super) fn marketplace_marker(agent: &str, config_root: &Path) -> PathBuf {
    agent_home(agent, config_root).join(".agentenv/marketplaces.json")
}

pub(super) fn read_marketplace_marker(path: &Path) -> Result<Vec<AppliedMarketplace>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    serde_json::from_slice(&fs::read(path).map_err(|e| err(12, format!("Cannot read marketplace state {}: {e}", path.display())))?)
        .map_err(|e| err(12, format!("Invalid marketplace state {}: {e}. Remove this state file and the matching managed agent home before retrying.", path.display())))
}

pub(super) fn atomic_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    let parent = path.parent().expect("state parent");
    fs::create_dir_all(parent).map_err(|e| err(12, e.to_string()))?;
    let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(|e| err(12, e.to_string()))?;
    serde_json::to_writer(&mut staged, value).map_err(|e| err(12, e.to_string()))?;
    staged.persist(path).map_err(|e| {
        err(
            12,
            format!("Cannot record state {}: {}", path.display(), e.error),
        )
    })?;
    Ok(())
}

fn native_marketplace_args(agent: &str, source: &str, entry: &Marketplace) -> Vec<String> {
    let mut args = vec!["plugin".into(), "marketplace".into(), "add".into()];
    let source_ref = crate::config::git_source(&entry.source)
        .ok()
        .and_then(|parsed| parsed.reference);
    let reference = entry.reference.as_deref().or(source_ref.as_deref());
    if agent == "claude" {
        let mut value = source.to_string();
        if let Some(reference) = reference {
            value.push('#');
            value.push_str(reference);
        }
        args.push(value);
        args.extend(["--scope".into(), "user".into()]);
        if let Some(sparse) = &entry.sparse {
            args.extend(["--sparse".into(), sparse.clone()]);
        }
    } else {
        args.push(source.to_string());
        if let Some(reference) = reference {
            args.extend(["--ref".into(), reference.to_string()]);
        }
        if let Some(sparse) = &entry.sparse {
            args.extend(["--sparse".into(), sparse.clone()]);
        }
    }
    args.push("--json".into());
    args
}

pub(super) fn parse_native_json(output: &[u8]) -> Option<Value> {
    serde_json::from_slice(output).ok().or_else(|| {
        String::from_utf8_lossy(output)
            .lines()
            .rev()
            .find_map(|line| serde_json::from_str(line).ok())
    })
}

fn native_name(output: &[u8], source: &str, agent: &str) -> Result<String> {
    parse_native_json(output)
        .and_then(|v| {
            v.get("name")
                .or_else(|| v.get("marketplaceName"))
                .or_else(|| v.get("marketplace").and_then(|m| m.get("name").or(Some(m))))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .filter(|name| !name.is_empty())
        .ok_or_else(|| err(12, format!("{agent} registered marketplace source '{source}', but did not report its native marketplace name. Inspect '{agent} plugin marketplace list --json' and update the native CLI if needed.")))
}

pub fn marketplaces_current(agent: &str, directory: &Path, config: &Config) -> bool {
    let marker = marketplace_marker(agent, &config.root);
    let Ok(applied) = read_marketplace_marker(&marker) else {
        return false;
    };
    let expected: Vec<_> = marketplaces(config, agent)
        .iter()
        .map(|m| marketplace_key(m))
        .collect();
    if !applied.iter().map(|m| &m.key).eq(expected.iter()) {
        return false;
    }
    registrations_present(agent, directory, config, &applied)
}

fn registrations_present(
    agent: &str,
    directory: &Path,
    config: &Config,
    applied: &[AppliedMarketplace],
) -> bool {
    if applied.is_empty() {
        return true;
    }
    let Some(executable) = crate::find_executable(agent) else {
        return false;
    };
    let agent_path = agent_home(agent, &config.root);
    let mut command = Command::new(executable);
    command
        .args(["plugin", "marketplace", "list", "--json"])
        .current_dir(directory)
        .env(
            if agent == "claude" {
                "CLAUDE_CONFIG_DIR"
            } else {
                "CODEX_HOME"
            },
            agent_path,
        );
    if agent == "claude" {
        command
            .env("ENABLE_CLAUDEAI_MCP_SERVERS", "false")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    }
    let Ok(output) = command.output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let Ok(data) = serde_json::from_slice::<Value>(&output.stdout) else {
        return false;
    };
    let rows = if agent == "codex" {
        data.get("marketplaces").and_then(Value::as_array)
    } else {
        data.as_array()
    };
    rows.is_some_and(|rows| {
        applied.iter().all(|item| {
            rows.iter().any(|row| {
                row.get("name").and_then(Value::as_str) == Some(item.native_name.as_str())
            })
        })
    })
}

pub(crate) fn cached_native_source(config: &Config, key: &crate::sources::SourceKey) -> bool {
    let mut found = false;
    for (agent, id) in [("codex", "codex"), ("claude", "claude-code")] {
        if !config.manifest.agents.iter().any(|enabled| enabled == id)
            || crate::find_executable(agent).is_none()
        {
            continue;
        }
        let entries = marketplaces(config, agent);
        let mut required = entries
            .iter()
            .filter(|entry| {
                crate::sources::SourceKey::new(
                    &entry.source_type,
                    &entry.source,
                    entry.reference.as_deref(),
                )
                .is_ok_and(|candidate| candidate == *key)
            })
            .peekable();
        if required.peek().is_none() {
            continue;
        }
        let Ok(applied) = read_marketplace_marker(&marketplace_marker(agent, &config.root)) else {
            return false;
        };
        let Some(items) = required
            .map(|entry| {
                applied
                    .iter()
                    .find(|item| item.key == marketplace_key(entry))
                    .cloned()
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        if !registrations_present(agent, &config.root, config, &items) {
            return false;
        }
        found = true;
    }
    found
}

pub fn preflight_marketplace_sources(
    config: &Config,
    sources: &crate::sources::PreparedSources,
) -> Result<()> {
    for agent in ["codex", "claude"] {
        let enabled = if agent == "claude" {
            "claude-code"
        } else {
            agent
        };
        if !config.manifest.agents.iter().any(|id| id == enabled)
            || crate::find_executable(agent).is_none()
        {
            continue;
        }
        let mut offline = Vec::new();
        for entry in marketplaces(config, agent) {
            if !sources.marketplace_refreshed(entry)? {
                offline.push(entry);
            }
        }
        if offline.is_empty() {
            continue;
        }
        let applied = read_marketplace_marker(&marketplace_marker(agent, &config.root))?;
        let mut required = Vec::new();
        for entry in offline {
            let item = applied.iter().find(|item| item.key == marketplace_key(entry)).ok_or_else(|| {
                err(12, format!("Apply blocked. The offline Marketplace '{}' has no local {agent} registration. Restore access to its repository and rerun agentenv apply to register it.", entry.source))
            })?;
            required.push(item.clone());
        }
        if !registrations_present(agent, &config.root, config, &required) {
            return Err(err(12, format!("Apply blocked. A required offline Marketplace is missing from the local {agent} home at {}. Check the Marketplace list in that home, restore access to the source, then rerun agentenv apply.", agent_home(agent, &config.root).display())));
        }
    }
    Ok(())
}

pub fn sync_marketplaces(
    agent: &str,
    directory: &Path,
    config: &Config,
    refresh: bool,
) -> Result<(BTreeSet<String>, Vec<String>)> {
    sync_marketplaces_with_sources(agent, directory, config, refresh, None, &mut |_| Ok(()))
}

pub(super) fn sync_marketplaces_with_sources(
    agent: &str,
    directory: &Path,
    config: &Config,
    refresh: bool,
    sources: Option<&crate::sources::PreparedSources>,
    progress: &mut dyn FnMut(crate::progress::Update<'_>) -> Result<()>,
) -> Result<(BTreeSet<String>, Vec<String>)> {
    let entries = marketplaces(config, agent);
    let marker = marketplace_marker(agent, &config.root);
    let mut applied = read_marketplace_marker(&marker)?;
    let expected: Vec<_> = entries.iter().map(|m| marketplace_key(m)).collect();
    if !expected.starts_with(&applied.iter().map(|m| m.key.clone()).collect::<Vec<_>>()) {
        return Err(err(12, format!("Marketplace declarations changed for {agent} in {}. Remove managed home {} and state {} before running agentenv apply, or restore the previous source order.",
            directory.display(), agent_home(agent, &config.root).display(), marker.display())));
    }
    if applied.len() == entries.len() && !marketplaces_current(agent, directory, config) {
        return Err(err(12, format!("A registered {agent} marketplace is missing from native home {}. Remove state {} after reviewing the home, then rerun agentenv apply.", agent_home(agent, &config.root).display(), marker.display())));
    }
    let mut changes = Vec::new();
    if refresh {
        let existing = applied.len();
        for (entry, item) in entries.iter().zip(applied.iter()).take(existing) {
            if !refreshable(entry) {
                continue;
            }
            if let Some(sources) = sources {
                if !sources.marketplace_refreshed(entry)? {
                    continue;
                }
            }
            let agent_path = agent_home(agent, &config.root);
            let executable = crate::find_executable(agent).ok_or_else(|| {
                err(
                    12,
                    format!("Native {agent} CLI is missing. Install it and ensure it is on PATH."),
                )
            })?;
            let action = if agent == "claude" {
                "update"
            } else {
                "upgrade"
            };
            let mut command = Command::new(executable);
            command
                .args(["plugin", "marketplace", action, &item.native_name, "--json"])
                .env("GIT_TERMINAL_PROMPT", "0")
                .current_dir(directory)
                .env(
                    if agent == "claude" {
                        "CLAUDE_CONFIG_DIR"
                    } else {
                        "CODEX_HOME"
                    },
                    &agent_path,
                );
            if agent == "claude" {
                command
                    .env("ENABLE_CLAUDEAI_MCP_SERVERS", "false")
                    .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
            }
            let subject = format!("marketplace {}", item.native_name);
            progress(crate::progress::Update::task(
                &subject,
                &format!("Fetch remote repository for {subject} using {agent}..."),
            ))?;
            let failed = match command.output() {
                Ok(output) if output.status.success() => None,
                Ok(output) => Some(format!("Git or native CLI exited with {}. Check the Git credential helper and network.", output.status)),
                Err(error) => Some(error.to_string()),
            };
            if let Some(error) = failed {
                if !registrations_present(agent, directory, config, std::slice::from_ref(item)) {
                    return Err(err(12, format!("{agent} Marketplace '{}' refresh failed and the local registration is missing. {error}", item.native_name)));
                }
                changes.push(format!("Warning: Could not refresh {agent} Marketplace '{}'. Keeping the local registration. {error}", item.native_name));
                continue;
            }
            changes.push(format!(
                "Refreshed {agent} marketplace '{}' for {}",
                item.native_name,
                directory.display()
            ));
        }
    }
    if applied.len() < entries.len() {
        let agent_path = ensure_home(agent, &config.root)?;
        let executable = crate::find_executable(agent).ok_or_else(|| err(12, format!("Native {agent} CLI is missing. Install it and ensure it is on PATH before running agentenv apply.")))?;
        for entry in entries.iter().skip(applied.len()) {
            let source = marketplace_source(config, entry)?;
            let args = native_marketplace_args(agent, &source, entry);
            let mut command = Command::new(&executable);
            command
                .env("GIT_TERMINAL_PROMPT", "0")
                .args(&args)
                .current_dir(directory)
                .env_remove("CODEX_HOME")
                .env_remove("CLAUDE_CONFIG_DIR")
                .env(
                    if agent == "claude" {
                        "CLAUDE_CONFIG_DIR"
                    } else {
                        "CODEX_HOME"
                    },
                    &agent_path,
                );
            if agent == "claude" {
                command
                    .env("ENABLE_CLAUDEAI_MCP_SERVERS", "false")
                    .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
            }
            let subject = format!(
                "marketplace {}",
                crate::sources::marketplace_name(&entry.source, &entry.source_type)
            );
            let message = if entry.source_type == MarketplaceType::Local {
                format!("Register local {subject} with {agent}...")
            } else {
                format!("Fetch remote repository for {subject} and register it with {agent}...")
            };
            progress(crate::progress::Update::task(&subject, &message))?;
            let output = command.output().map_err(|e| {
                err(
                    12,
                    format!(
                        "Cannot run {agent} marketplace add for source '{}': {e}",
                        entry.source
                    ),
                )
            })?;
            if !output.status.success() {
                return Err(err(12, format!("{agent} marketplace add failed for source '{}' in {} ({}). Check the source, Git credential helper and network, then rerun agentenv apply.",
                    source, directory.display(), output.status)));
            }
            let name = native_name(&output.stdout, &source, agent)?;
            if applied.iter().any(|item| item.native_name == name) {
                return Err(err(12, format!("{agent} reported duplicate marketplace name '{name}' for source '{source}'. Give the marketplace manifests distinct names, then reset this managed home and rerun agentenv apply.")));
            }
            applied.push(AppliedMarketplace {
                key: marketplace_key(entry),
                native_name: name.clone(),
            });
            atomic_json(&marker, &applied)?;
            changes.push(format!(
                "Registered {agent} marketplace '{}' from '{}' in {}",
                name,
                source,
                directory.display()
            ));
        }
    }
    Ok((
        applied.into_iter().map(|m| m.native_name).collect(),
        changes,
    ))
}
