use super::home::{agent_home, dir_hash, ensure_home};
use super::marketplaces::{
    applies, atomic_json, marketplace_marker, parse_native_json, read_marketplace_marker,
};
use crate::config::{version_matches, Config, Plugin, ProjectPath};
use crate::{err, home, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn path_for<'a>(
    config: &'a Config,
    root: &Path,
    directory: &Path,
) -> Option<&'a ProjectPath> {
    config
        .manifest
        .project
        .paths
        .iter()
        .filter_map(|project_path| {
            let path = crate::config::canonical(&root.join(&project_path.path)).ok()?;
            if directory.starts_with(&path) {
                Some((path.components().count(), project_path))
            } else {
                None
            }
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, project_path)| project_path)
}

fn plugin_version(
    output: &[u8],
    agent: &str,
    selector: &str,
    agent_path: &Path,
    directory: &Path,
) -> Result<String> {
    if let Some(version) = parse_native_json(output)
        .and_then(|v| v.get("version").and_then(Value::as_str).map(str::to_string))
    {
        return Ok(version);
    }
    let executable = crate::find_executable(agent)
        .ok_or_else(|| err(12, format!("Native {agent} CLI disappeared from PATH")))?;
    let mut command = Command::new(executable);
    command
        .args(["plugin", "list", "--json"])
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
    let result = command
        .output()
        .map_err(|e| err(12, format!("Cannot inspect installed {agent} plugins: {e}")))?;
    if !result.status.success() {
        return Err(err(
            12,
            format!(
                "Cannot inspect installed {agent} plugins: {}",
                String::from_utf8_lossy(&result.stderr).trim()
            ),
        ));
    }
    let data: Value = serde_json::from_slice(&result.stdout)
        .map_err(|e| err(12, format!("Invalid {agent} plugin list JSON: {e}")))?;
    let entries = if agent == "codex" {
        data.get("installed").and_then(Value::as_array)
    } else {
        data.as_array()
    };
    entries.and_then(|rows| rows.iter().find(|row| {
        let id = row.get("pluginId").or_else(|| row.get("id")).and_then(Value::as_str).unwrap_or("");
        id == selector
    })).and_then(|row| row.get("version").and_then(Value::as_str)).map(str::to_string)
        .ok_or_else(|| err(12, format!("{agent} installed plugin '{selector}', but its version could not be determined. Check '{agent} plugin list --json'.")))
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct AppliedPlugin {
    pub(super) key: String,
    pub(super) version: Option<String>,
}

pub(super) fn plugin_marker(agent: &str, directory: &Path) -> Result<PathBuf> {
    Ok(home()?
        .join(".agentenv/state/plugins")
        .join(dir_hash(directory)?)
        .join(format!("{agent}.json")))
}

fn plugin_key(plugin: &Plugin) -> String {
    format!("{}|{}", plugin.id, plugin.version.as_deref().unwrap_or(""))
}

pub fn sync_plugins(
    agent: &str,
    directory: &Path,
    project_root: &Path,
    config: &Config,
    names: &BTreeSet<String>,
) -> Result<Vec<String>> {
    let desired: Vec<&Plugin> = config
        .manifest
        .project
        .plugins
        .iter()
        .filter(|p| applies(&p.agents, agent))
        .collect();
    for plugin in &desired {
        let market = plugin
            .id
            .rsplit_once('@')
            .expect("validated plugin selector")
            .1;
        if !names.contains(market) {
            return Err(err(12, format!("Plugin '{}' requires native {agent} marketplace '{market}', but the configured sources registered [{}]. Check the marketplace manifest's name or plugin id, then rerun agentenv apply.", plugin.id, names.iter().cloned().collect::<Vec<_>>().join(", "))));
        }
    }
    let marker = plugin_marker(agent, directory)?;
    let mut applied: Vec<AppliedPlugin> = if marker.exists() {
        serde_json::from_slice(&fs::read(&marker).map_err(|e| err(12, e.to_string()))?).map_err(
            |e| {
                err(
                    12,
                    format!("Invalid plugin state {}: {e}", marker.display()),
                )
            },
        )?
    } else {
        Vec::new()
    };
    let keys: Vec<String> = desired.iter().map(|p| plugin_key(p)).collect();
    if !keys.starts_with(&applied.iter().map(|p| p.key.clone()).collect::<Vec<_>>()) {
        return Err(err(12, format!("Plugin declarations changed for {agent} in {}. Remove managed home {} and plugin state {} before running agentenv apply.", directory.display(), agent_home(agent, directory)?.display(), marker.display())));
    }
    if applied.len() == desired.len() {
        if !plugins_current(agent, directory, project_root, config) {
            return Err(err(12, format!("A recorded {agent} plugin is missing or has a different version in native home {}. Remove state {} after reviewing the home, then rerun agentenv apply.", agent_home(agent, directory)?.display(), marker.display())));
        }
        return Ok(Vec::new());
    }
    let agent_path = ensure_home(agent, directory)?;
    let executable = crate::find_executable(agent).ok_or_else(|| {
        err(
            12,
            format!("Native {agent} CLI is missing. Install it and ensure it is on PATH."),
        )
    })?;
    let mut changes = Vec::new();
    for plugin in desired.iter().skip(applied.len()) {
        let selector = plugin.id.as_str();
        let args = if agent == "claude" {
            vec!["plugin", "install", &selector, "--scope", "user", "--json"]
        } else {
            vec!["plugin", "add", &selector, "--json"]
        };
        let mut command = Command::new(&executable);
        command.args(&args).current_dir(project_root).env(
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
        let output = command.output().map_err(|e| {
            err(
                12,
                format!("Cannot install {agent} plugin '{selector}': {e}"),
            )
        })?;
        if !output.status.success() {
            return Err(err(12, format!("{agent} plugin install failed for '{selector}' in {}: {}. Check that the plugin exists in the configured marketplace; a native confirmation may require an interactive install.", directory.display(), String::from_utf8_lossy(&output.stderr).trim())));
        }
        let version = if plugin.version.is_some() {
            Some(plugin_version(
                &output.stdout,
                agent,
                selector,
                &agent_path,
                project_root,
            )?)
        } else {
            parse_native_json(&output.stdout)
                .and_then(|v| v.get("version").and_then(Value::as_str).map(str::to_string))
        };
        if let Some(requested) = &plugin.version {
            let actual = version
                .as_deref()
                .expect("version inspected when requested");
            if !version_matches(requested, actual) {
                return Err(err(12, format!("Plugin '{selector}' installed version {actual}, which does not satisfy requested {requested}. The native install command cannot select a version. Update the plugin or marketplace with the native CLI, pin a compatible marketplace ref, or change the constraint.")));
            }
        }
        applied.push(AppliedPlugin {
            key: plugin_key(plugin),
            version: version.clone(),
        });
        atomic_json(&marker, &applied)?;
        changes.push(match version {
            Some(version) => format!(
                "Installed {agent} plugin '{selector}' version {version} for {}",
                directory.display()
            ),
            None => format!(
                "Installed {agent} plugin '{selector}' for {}",
                directory.display()
            ),
        });
    }
    Ok(changes)
}

pub fn plugins_current(
    agent: &str,
    directory: &Path,
    project_root: &Path,
    config: &Config,
) -> bool {
    let Ok(marker) = plugin_marker(agent, directory) else {
        return false;
    };
    let Ok(market_marker) = marketplace_marker(agent, directory) else {
        return false;
    };
    let Ok(markets) = read_marketplace_marker(&market_marker) else {
        return false;
    };
    let names: BTreeSet<_> = markets.into_iter().map(|m| m.native_name).collect();
    let desired: Vec<&Plugin> = config
        .manifest
        .project
        .plugins
        .iter()
        .filter(|p| applies(&p.agents, agent))
        .collect();
    if desired.iter().any(|plugin| {
        !names.contains(
            plugin
                .id
                .rsplit_once('@')
                .expect("validated plugin selector")
                .1,
        )
    }) {
        return false;
    }
    if !marker.exists() {
        return desired.is_empty();
    }
    let Some(applied) = fs::read(marker)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<AppliedPlugin>>(&bytes).ok())
    else {
        return false;
    };
    if applied.len() != desired.len()
        || !applied.iter().zip(&desired).all(|(item, plugin)| {
            item.key == plugin_key(plugin)
                && plugin.version.as_deref().is_none_or(|requested| {
                    item.version
                        .as_deref()
                        .is_some_and(|version| version_matches(requested, version))
                })
        })
    {
        return false;
    }
    if desired.is_empty() {
        return true;
    }
    let Some(executable) = crate::find_executable(agent) else {
        return false;
    };
    let Ok(agent_path) = agent_home(agent, directory) else {
        return false;
    };
    let mut command = Command::new(executable);
    command
        .args(["plugin", "list", "--json"])
        .current_dir(project_root)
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
    let entries = if agent == "codex" {
        data.get("installed").and_then(Value::as_array)
    } else {
        data.as_array()
    };
    entries.is_some_and(|rows| {
        applied.iter().zip(&desired).all(|(item, plugin)| {
            rows.iter().any(|row| {
                let id = row
                    .get("pluginId")
                    .or_else(|| row.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                id == item.key.split('|').next().unwrap_or("")
                    && plugin.version.as_deref().is_none_or(|requested| {
                        row.get("version")
                            .and_then(Value::as_str)
                            .is_some_and(|actual| version_matches(requested, actual))
                    })
            })
        })
    })
}
