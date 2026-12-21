use super::home::{agent_home, ensure_home};
use crate::config::{marketplace_source, Config, Marketplace, MarketplaceType};
use crate::{err, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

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

pub(super) fn marketplace_key(entry: &Marketplace) -> String {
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
    #[serde(default)]
    native_identity: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize)]
struct MarketplaceIntent {
    key: String,
    before: BTreeSet<String>,
    native_name: Option<String>,
}

fn intent_path(agent: &str, root: &Path) -> PathBuf {
    agent_home(agent, root).join(".agentenv/marketplace-intent.json")
}

fn read_intent(agent: &str, root: &Path) -> Result<Option<MarketplaceIntent>> {
    let path = intent_path(agent, root);
    crate::workspace::validate_parent(&path, root)?;
    match crate::workspace::read_copy(&path)? {
        None => Ok(None),
        Some(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|error| {
            err(
                12,
                format!("Invalid Marketplace intent {}: {error}", path.display()),
            )
        }),
    }
}

fn clear_intent(agent: &str, root: &Path) -> Result<()> {
    let path = intent_path(agent, root);
    fs::remove_file(&path)
        .map_err(|error| err(12, format!("Cannot clear {}: {error}", path.display())))
}

pub(super) fn recover_marketplace_intent(agent: &str, directory: &Path, root: &Path) -> Result<()> {
    let Some(intent) = read_intent(agent, root)? else {
        return Ok(());
    };
    let names = native_market_names(agent, directory, root)?;
    let marker = marketplace_marker(agent, root);
    let mut applied = read_marketplace_marker(&marker)?;
    if let Some(name) = intent.native_name {
        if !names.contains(&name) {
            return Err(err(
                12,
                format!(
                    "Pending {agent} Marketplace '{name}' is missing. Review {} before retrying.",
                    intent_path(agent, root).display()
                ),
            ));
        }
        if !applied.iter().any(|entry| entry.key == intent.key) {
            if applied.iter().any(|entry| entry.native_name == name) {
                return Err(err(
                    12,
                    format!("Conflicting {agent} Marketplace ownership for '{name}'."),
                ));
            }
            let identity = native_market_identities(agent, directory, root)?
                .remove(&name)
                .flatten();
            applied.push(AppliedMarketplace {
                key: intent.key,
                native_name: name,
                native_identity: identity,
            });
            atomic_json(&marker, &applied)?;
        }
    } else if names != intent.before {
        return Err(err(12, format!("Ambiguous interrupted {agent} Marketplace registration. Review native registrations and {} before retrying.", intent_path(agent, root).display())));
    }
    clear_intent(agent, root)
}

pub(super) fn marketplace_marker(agent: &str, config_root: &Path) -> PathBuf {
    agent_home(agent, config_root).join(".agentenv/marketplaces.json")
}

pub(super) fn read_marketplace_marker(path: &Path) -> Result<Vec<AppliedMarketplace>> {
    if let Some(parent) = path.parent() {
        match fs::symlink_metadata(parent) {
            Ok(metadata) if metadata.is_dir() => (),
            Ok(_) => {
                return Err(err(
                    12,
                    format!("Unsafe Marketplace state directory {}.", parent.display()),
                ))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(err(
                    12,
                    format!("Cannot inspect {}: {error}", parent.display()),
                ))
            }
        }
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => (),
        Ok(_) => {
            return Err(err(
                12,
                format!("Unsafe Marketplace state {}.", path.display()),
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(err(
                12,
                format!("Cannot inspect {}: {error}", path.display()),
            ))
        }
    }
    let applied: Vec<AppliedMarketplace> = serde_json::from_slice(&fs::read(path).map_err(|e| err(12, format!("Cannot read marketplace state {}: {e}", path.display())))?)
        .map_err(|e| err(12, format!("Invalid marketplace state {}: {e}. Review the state and restore a valid ownership record before retrying.", path.display())))?;
    if applied
        .iter()
        .any(|entry| !crate::config::valid_native_name(&entry.native_name))
    {
        return Err(err(
            12,
            format!("Invalid native Marketplace name in {}.", path.display()),
        ));
    }
    Ok(applied)
}

pub(crate) fn atomic_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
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
    if !matches!(read_intent(agent, &config.root), Ok(None)) {
        return false;
    }
    let marker = marketplace_marker(agent, &config.root);
    let Ok(applied) = read_marketplace_marker(&marker) else {
        return false;
    };
    let expected: BTreeSet<_> = marketplaces(config, agent)
        .into_iter()
        .map(marketplace_key)
        .collect();
    if applied
        .iter()
        .map(|item| item.key.clone())
        .collect::<BTreeSet<_>>()
        != expected
    {
        return false;
    }
    verify_market_identities(agent, directory, &config.root, &applied).is_ok()
        && registrations_present(agent, directory, config, &applied)
}

pub(super) fn registrations_present(
    agent: &str,
    directory: &Path,
    config: &Config,
    applied: &[AppliedMarketplace],
) -> bool {
    if applied.is_empty() {
        return true;
    }
    let Ok(mut command) = super::plugins::native_command(agent, directory, &config.root) else {
        return false;
    };
    command.args(["plugin", "marketplace", "list", "--json"]);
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
    let expected: BTreeSet<_> = entries.iter().map(|entry| marketplace_key(entry)).collect();
    if applied.iter().any(|item| !expected.contains(&item.key)) {
        return Err(err(
            12,
            format!("Retire obsolete {agent} Marketplaces before registering new sources."),
        ));
    }
    // Match by source identity, independently of declaration order.
    applied.sort_by_key(|item| {
        entries
            .iter()
            .position(|entry| marketplace_key(entry) == item.key)
    });
    if !registrations_present(agent, directory, config, &applied) {
        let names = native_market_names(agent, directory, &config.root)?;
        applied.retain(|item| names.contains(&item.native_name));
        atomic_json(&marker, &applied)?;
    }
    verify_market_identities(agent, directory, &config.root, &applied)?;
    let existing_keys: BTreeSet<_> = applied.iter().map(|item| item.key.clone()).collect();
    let mut changes = Vec::new();
    if refresh {
        for entry in &entries {
            let Some(item) = applied
                .iter()
                .find(|item| item.key == marketplace_key(entry))
            else {
                continue;
            };
            if !refreshable(entry) {
                continue;
            }
            if let Some(sources) = sources {
                if !sources.marketplace_refreshed(entry)? {
                    continue;
                }
            }
            let action = if agent == "claude" {
                "update"
            } else {
                "upgrade"
            };
            let mut command = super::plugins::native_command(agent, directory, &config.root)?;
            command
                .args(["plugin", "marketplace", action, &item.native_name, "--json"])
                .env("GIT_TERMINAL_PROMPT", "0");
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
    if existing_keys.len() < entries.len() {
        ensure_home(agent, &config.root)?;
        for entry in entries
            .iter()
            .filter(|entry| !existing_keys.contains(&marketplace_key(entry)))
        {
            let source = marketplace_source(config, entry)?;
            let args = native_marketplace_args(agent, &source, entry);
            let mut command = super::plugins::native_command(agent, directory, &config.root)?;
            command.env("GIT_TERMINAL_PROMPT", "0").args(&args);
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
            let intent = MarketplaceIntent {
                key: marketplace_key(entry),
                before: native_market_names(agent, directory, &config.root)?,
                native_name: None,
            };
            atomic_json(&intent_path(agent, &config.root), &intent)?;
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
            if !crate::config::valid_native_name(&name) {
                return Err(err(12, format!("{agent} returned an invalid Marketplace name. Review the pending registration.")));
            }
            if intent.before.contains(&name) {
                return Err(err(12, format!("Native {agent} Marketplace '{name}' already existed without matching AgentEnv ownership. Review the registration and {}.", intent_path(agent, &config.root).display())));
            }
            let intent = MarketplaceIntent {
                native_name: Some(name.clone()),
                ..intent
            };
            atomic_json(&intent_path(agent, &config.root), &intent)?;

            if applied.iter().any(|item| item.native_name == name) {
                return Err(err(12, format!("{agent} reported duplicate marketplace name '{name}' for source '{source}'. Give the marketplace manifests distinct names, then reset this managed home and rerun agentenv apply.")));
            }
            let identity = native_market_identities(agent, directory, &config.root)?
                .remove(&name)
                .ok_or_else(|| {
                    err(
                        12,
                        format!("{agent} did not report newly registered Marketplace '{name}'."),
                    )
                })?;
            applied.push(AppliedMarketplace {
                key: marketplace_key(entry),
                native_name: name.clone(),
                native_identity: identity,
            });
            atomic_json(&marker, &applied)?;
            clear_intent(agent, &config.root)?;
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

fn native_market_identities(
    agent: &str,
    directory: &Path,
    root: &Path,
) -> Result<std::collections::BTreeMap<String, Option<Value>>> {
    let output = super::plugins::native_command(agent, directory, root)?
        .args(["plugin", "marketplace", "list", "--json"])
        .output()
        .map_err(|error| err(12, format!("Cannot inspect {agent} Marketplaces: {error}")))?;
    if !output.status.success() {
        return Err(err(12, format!("Cannot inspect {agent} Marketplaces ({}). Check the native CLI and its managed home.", output.status)));
    }
    let data: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| err(12, format!("Invalid {agent} Marketplace list: {error}")))?;
    let rows = if agent == "codex" {
        data.get("marketplaces").and_then(Value::as_array)
    } else {
        data.as_array()
    }
    .ok_or_else(|| err(12, format!("Invalid {agent} Marketplace list.")))?;
    let mut identities = std::collections::BTreeMap::new();
    for row in rows {
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| err(12, format!("Invalid {agent} Marketplace identity.")))?;
        let source: serde_json::Map<String, Value> =
            ["marketplaceSource", "source", "path", "repo", "ref"]
                .into_iter()
                .filter_map(|key| {
                    row.get(key)
                        .filter(|value| !value.is_null())
                        .map(|value| (key.to_string(), value.clone()))
                })
                .collect();
        let identity = (!source.is_empty()).then_some(Value::Object(source));
        if identities.insert(name.to_string(), identity).is_some() {
            return Err(err(
                12,
                format!("Duplicate native {agent} Marketplace '{name}'."),
            ));
        }
    }
    Ok(identities)
}

fn native_market_names(agent: &str, directory: &Path, root: &Path) -> Result<BTreeSet<String>> {
    Ok(native_market_identities(agent, directory, root)?
        .into_keys()
        .collect())
}

fn verify_market_identities(
    agent: &str,
    directory: &Path,
    root: &Path,
    applied: &[AppliedMarketplace],
) -> Result<()> {
    if applied.is_empty() {
        return Ok(());
    }
    let native = native_market_identities(agent, directory, root)?;
    for item in applied {
        let Some(actual) = native.get(&item.native_name).and_then(Option::as_ref) else {
            continue;
        };
        let changed = item
            .native_identity
            .as_ref()
            .is_some_and(|expected| actual != expected);
        if changed {
            return Err(err(12, format!("Native {agent} Marketplace '{}' changed source outside AgentEnv. Review its registration before continuing.", item.native_name)));
        }
    }
    Ok(())
}

fn obsolete_markets(agent: &str, config: &Config) -> Result<Vec<AppliedMarketplace>> {
    let desired: BTreeSet<_> = marketplaces(config, agent)
        .into_iter()
        .map(marketplace_key)
        .collect();
    Ok(
        read_marketplace_marker(&marketplace_marker(agent, &config.root))?
            .into_iter()
            .filter(|item| !desired.contains(&item.key))
            .collect(),
    )
}

pub fn retirement_preview(agent: &str, directory: &Path, config: &Config) -> Result<Vec<String>> {
    let applied = read_marketplace_marker(&marketplace_marker(agent, &config.root))?;
    verify_market_identities(agent, directory, &config.root, &applied)?;
    let obsolete = obsolete_markets(agent, config)?;
    if obsolete.is_empty() {
        return Ok(Vec::new());
    }
    let installed = super::plugins::installed_plugins(agent, directory, &config.root)?;
    for item in &obsolete {
        for (selector, entries) in &installed {
            if selector
                .rsplit_once('@')
                .is_some_and(|(_, name)| name == item.native_name)
            {
                for entry in entries {
                    if entry.scope != "user"
                        || !super::plugins::owns_native_plugin(
                            agent,
                            &config.root,
                            selector,
                            entry,
                        )?
                    {
                        return Err(err(12, format!("Cannot retire {agent} Marketplace '{}': native plugin '{selector}' in scope '{}' is unowned or changed. Review it first.", item.native_name, entry.scope)));
                    }
                }
            }
        }
    }
    Ok(obsolete
        .iter()
        .map(|item| format!("Retire managed {agent} Marketplace '{}'", item.native_name))
        .collect())
}

/// Called after managed plugin removals. Native marketplace removal can uninstall plugins.
pub(super) fn retire_marketplaces(
    agent: &str,
    directory: &Path,
    config: &Config,
) -> Result<Vec<String>> {
    let obsolete = obsolete_markets(agent, config)?;
    if obsolete.is_empty() {
        return Ok(Vec::new());
    }
    let installed = super::plugins::installed_plugins(agent, directory, &config.root)?;
    let mut applied = read_marketplace_marker(&marketplace_marker(agent, &config.root))?;
    let mut names = native_market_names(agent, directory, &config.root)?;
    let mut changes = Vec::new();
    for item in obsolete {
        if installed.keys().any(|selector| {
            selector
                .rsplit_once('@')
                .is_some_and(|(_, name)| name == item.native_name)
        }) {
            return Err(err(12, format!("Cannot retire {agent} Marketplace '{}': native plugins still reference it. Review them first.", item.native_name)));
        }
        if names.contains(&item.native_name) {
            let mut command = super::plugins::native_command(agent, directory, &config.root)?;
            command.args(["plugin", "marketplace", "remove", &item.native_name]);
            if agent == "claude" {
                command.args(["--scope", "user"]);
            }
            command.arg("--json");
            let output = command
                .output()
                .map_err(|error| err(12, format!("Cannot retire {agent} Marketplace: {error}")))?;
            if !output.status.success() {
                return Err(err(12, format!("Cannot retire {agent} Marketplace '{}' ({}). Check the native CLI and retry apply.", item.native_name, output.status)));
            }
            names = native_market_names(agent, directory, &config.root)?;
            if names.contains(&item.native_name) {
                return Err(err(
                    12,
                    format!(
                        "{agent} still reports Marketplace '{}' after removal.",
                        item.native_name
                    ),
                ));
            }
        }
        applied.retain(|entry| entry.key != item.key);
        atomic_json(&marketplace_marker(agent, &config.root), &applied)?;
        changes.push(format!(
            "Retired managed {agent} Marketplace '{}'",
            item.native_name
        ));
    }
    Ok(changes)
}

pub(super) fn preflight_reconciliation_sources(agent: &str, config: &Config) -> Result<()> {
    for entry in marketplaces(config, agent) {
        marketplace_source(config, entry)?;
    }
    Ok(())
}

pub fn marketplace_preview(agent: &str, directory: &Path, config: &Config) -> Result<Vec<String>> {
    preflight_reconciliation_sources(agent, config)?;
    if read_intent(agent, &config.root)?.is_some() {
        return Err(err(
            12,
            format!(
                "Interrupted {agent} Marketplace registration. Run agentenv apply to recover it."
            ),
        ));
    }
    let mut actions = retirement_preview(agent, directory, config)?;
    let applied = read_marketplace_marker(&marketplace_marker(agent, &config.root))?;
    let present = if applied.is_empty() {
        BTreeSet::new()
    } else {
        native_market_names(agent, directory, &config.root)?
    };
    for entry in marketplaces(config, agent) {
        let key = marketplace_key(entry);
        match applied.iter().find(|item| item.key == key) {
            Some(item) if present.contains(&item.native_name) => {
                if refreshable(entry) {
                    actions.push(format!(
                        "Refresh {agent} Marketplace '{}'",
                        item.native_name
                    ));
                }
            }
            Some(item) => {
                actions.push(format!("Repair {agent} Marketplace '{}'", item.native_name))
            }
            None => actions.push(format!(
                "Register {agent} Marketplace '{}'",
                crate::git_url::redact(&entry.source)
            )),
        }
    }
    Ok(actions)
}
