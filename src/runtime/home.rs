use super::marketplaces::{applies, marketplace_marker, marketplaces, read_marketplace_marker};
use super::plugins::{plugin_marker, AppliedPlugin};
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
    let Some(default_keys) = super::defaults::allowed_claude_keys(&path) else {
        return false;
    };
    let has_command_rules =
        super::native_rules::has_marker(&super::native_rules::claude_marker(&path))
            .unwrap_or(false);
    if !default_keys.is_empty() {
        let settings = path.join("settings.json");
        if !settings.exists() {
            return true;
        }
        return fs::read(settings)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|value| value.is_object());
    }
    if marketplaces(config, "claude").is_empty() {
        let settings = path.join("settings.json");
        if !settings.exists() {
            return true;
        }
        let Ok(bytes) = fs::read(settings) else {
            return false;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return false;
        };
        value.as_object().is_some_and(|object| {
            object.keys().all(|key| {
                default_keys.contains(key) || (key == "permissions" && has_command_rules)
            })
        })
    } else {
        let settings = path.join("settings.json");
        if !settings.exists() {
            return true;
        }
        let expected_plugins = config
            .manifest
            .project
            .plugins
            .iter()
            .filter(|plugin| applies(&plugin.agents, "claude"))
            .count();
        let Some(value) = fs::read(&settings)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        else {
            return false;
        };
        let market_marker = marketplace_marker("claude", &config.root);
        let Ok(markets) = read_marketplace_marker(&market_marker) else {
            return false;
        };
        let allowed_markets: std::collections::BTreeSet<_> =
            markets.iter().map(|m| m.native_name.as_str()).collect();
        let plugin_marker = plugin_marker("claude", &config.root);
        let installed: Vec<AppliedPlugin> = if plugin_marker.exists() {
            let Ok(bytes) = fs::read(&plugin_marker) else {
                return false;
            };
            let Ok(items) = serde_json::from_slice(&bytes) else {
                return false;
            };
            items
        } else {
            Vec::new()
        };
        let allowed_plugins: std::collections::BTreeSet<_> = installed
            .iter()
            .filter_map(|p| p.key.split('|').next())
            .collect();
        value.as_object().is_some_and(|object| {
            object.iter().all(|(key, value)| {
                if default_keys.contains(key) || (key == "permissions" && has_command_rules) {
                    return true;
                }
                let allowed = if key == "extraKnownMarketplaces" {
                    &allowed_markets
                } else if key == "enabledPlugins" && expected_plugins > 0 {
                    &allowed_plugins
                } else {
                    return false;
                };
                value.as_object().is_some_and(|entries| {
                    entries.keys().all(|entry| allowed.contains(entry.as_str()))
                })
            })
        })
    }
}
