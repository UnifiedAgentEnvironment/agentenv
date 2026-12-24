use super::home::{agent_home, agent_state};
use super::marketplaces::{
    applies, atomic_json, marketplace_key, marketplace_marker, marketplaces,
    read_marketplace_marker,
};
use crate::config::{version_matches, Config, ProjectPath};
use crate::{err, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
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
            directory
                .starts_with(&path)
                .then_some((path.components().count(), project_path))
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, project_path)| project_path)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ManagedPlugin {
    constraint: Option<String>,
    version: Option<String>,
    marketplace: Option<String>,
    #[serde(default)]
    native_identity: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "lowercase")]
enum Intent {
    Install {
        selector: String,
        constraint: Option<String>,
        marketplace: Option<String>,
    },
    Remove {
        selector: String,
    },
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct State {
    plugins: BTreeMap<String, ManagedPlugin>,
    pending: Option<Intent>,
}

fn marker(agent: &str, root: &Path) -> PathBuf {
    agent_state(agent, root).join("plugins.json")
}

fn valid_selector(selector: &str) -> bool {
    selector.split_once('@').is_some_and(|(plugin, market)| {
        crate::config::valid_native_name(plugin) && crate::config::valid_native_name(market)
    })
}

fn read_state(agent: &str, root: &Path) -> Result<State> {
    let path = marker(agent, root);
    crate::workspace::validate_parent(&path, root)?;
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => (),
        Ok(_) => return Err(err(12, format!("Unsafe plugin state {}.", path.display()))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(State::default()),
        Err(error) => {
            return Err(err(
                12,
                format!("Cannot inspect {}: {error}", path.display()),
            ))
        }
    }
    let bytes = fs::read(&path)
        .map_err(|error| err(12, format!("Cannot read {}: {error}", path.display())))?;
    let state: State = serde_json::from_slice(&bytes).map_err(|error| {
        err(
            12,
            format!("Invalid plugin state {}: {error}", path.display()),
        )
    })?;
    if state
        .plugins
        .keys()
        .any(|selector| !valid_selector(selector))
        || state.pending.as_ref().is_some_and(|intent| match intent {
            Intent::Install { selector, .. } | Intent::Remove { selector } => {
                !valid_selector(selector)
            }
        })
    {
        return Err(err(
            12,
            format!("Invalid plugin selector in {}.", path.display()),
        ));
    }
    Ok(state)
}

fn save(agent: &str, root: &Path, state: &State) -> Result<()> {
    atomic_json(&marker(agent, root), state)
}

pub(super) fn native_command(agent: &str, directory: &Path, root: &Path) -> Result<Command> {
    let executable = crate::find_executable(agent).ok_or_else(|| {
        err(
            12,
            format!("Native {agent} CLI is unavailable. Install it and rerun agentenv apply."),
        )
    })?;
    let mut command = Command::new(executable);
    command
        .current_dir(directory)
        .env_remove("CODEX_HOME")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env(
            if agent == "claude" {
                "CLAUDE_CONFIG_DIR"
            } else {
                "CODEX_HOME"
            },
            agent_home(agent, root),
        );
    if agent == "codex" {
        let config = crate::config::load(root)?;
        let workspace = crate::workspace::get(root)?;
        let active = workspace
            .as_ref()
            .map_or(&[][..], |workspace| workspace.active_profiles.as_slice());
        for value in super::defaults::codex_session_overrides(&config, directory, active)? {
            command.args(["-c", &value]);
        }
    }
    if agent == "claude" {
        command
            .env("ENABLE_CLAUDEAI_MCP_SERVERS", "false")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    }
    Ok(command)
}

#[derive(Debug, Clone)]
pub(super) struct NativePlugin {
    pub(super) version: Option<String>,
    pub(super) scope: String,
    pub(super) identity: Option<Value>,
}

pub(super) fn installed_plugins(
    agent: &str,
    directory: &Path,
    root: &Path,
) -> Result<BTreeMap<String, Vec<NativePlugin>>> {
    if !agent_home(agent, root).exists() {
        return Ok(BTreeMap::new());
    }
    let output = native_command(agent, directory, root)?
        .args(["plugin", "list", "--json"])
        .output()
        .map_err(|error| err(12, format!("Cannot inspect {agent} plugins: {error}")))?;
    if !output.status.success() {
        return Err(err(
            12,
            format!(
                "Cannot inspect {agent} plugins ({}). Check the native CLI and its managed home.",
                output.status
            ),
        ));
    }
    let data: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| err(12, format!("Invalid {agent} plugin list JSON: {error}")))?;
    let rows = if agent == "codex" {
        data.get("installed").and_then(Value::as_array)
    } else {
        data.as_array()
    }
    .ok_or_else(|| err(12, format!("Invalid {agent} installed plugin list.")))?;
    let mut plugins = BTreeMap::<String, Vec<NativePlugin>>::new();
    for row in rows {
        let id = row
            .get("pluginId")
            .or_else(|| row.get("id"))
            .and_then(Value::as_str)
            .filter(|id| id.contains('@'))
            .ok_or_else(|| err(12, format!("Invalid plugin identity in {agent} list.")))?;
        let scope = match row.get("scope").and_then(Value::as_str) {
            Some(scope) => scope.to_string(),
            None if agent == "codex" => "user".into(),
            None => return Err(err(12, format!("Missing Claude plugin scope for '{id}'."))),
        };
        let version = row
            .get("version")
            .and_then(Value::as_str)
            .filter(|version| !version.is_empty() && *version != "unknown")
            .map(str::to_string);
        let identity: serde_json::Map<String, Value> =
            ["source", "marketplaceSource", "installPath", "gitCommitSha"]
                .into_iter()
                .filter_map(|key| {
                    row.get(key)
                        .filter(|value| !value.is_null())
                        .map(|value| (key.to_string(), value.clone()))
                })
                .collect();
        let identity = (!identity.is_empty()).then_some(Value::Object(identity));
        plugins
            .entry(id.to_string())
            .or_default()
            .push(NativePlugin {
                version,
                scope,
                identity,
            });
    }
    Ok(plugins)
}

fn managed_plugin<'a>(
    agent: &str,
    native: &'a BTreeMap<String, Vec<NativePlugin>>,
    selector: &str,
) -> Result<Option<&'a NativePlugin>> {
    let mut matches = native
        .get(selector)
        .into_iter()
        .flatten()
        .filter(|plugin| plugin.scope == if agent == "claude" { "project" } else { "user" });
    let found = matches.next();
    if matches.next().is_some() {
        return Err(err(
            12,
            format!("Multiple managed installations of '{selector}'. Review native plugin state."),
        ));
    }
    Ok(found)
}

fn desired<'a>(agent: &str, config: &'a Config) -> BTreeMap<&'a str, Option<&'a str>> {
    let id = if agent == "claude" {
        "claude-code"
    } else {
        "codex"
    };
    if !config.manifest.agents.iter().any(|enabled| enabled == id) {
        return BTreeMap::new();
    }
    config
        .manifest
        .project
        .plugins
        .iter()
        .filter(|plugin| applies(&plugin.agents, agent))
        .map(|plugin| (plugin.id.as_str(), plugin.version.as_deref()))
        .collect()
}

fn compatible(constraint: Option<&str>, version: Option<&str>) -> bool {
    constraint
        .is_none_or(|requested| version.is_some_and(|actual| version_matches(requested, actual)))
}

fn owned_matches(selector: &str, record: &ManagedPlugin, native: &NativePlugin) -> Result<()> {
    let version_matches = record.version.is_some() && native.version == record.version;
    let identity_matches =
        record.native_identity.is_some() && native.identity == record.native_identity;
    let identity_changed =
        record.native_identity.is_some() && native.identity != record.native_identity;
    if identity_changed || !(version_matches || (record.version.is_none() && identity_matches)) {
        return Err(err(12, format!("Ownership of {selector} is uncertain. Recorded version {:?}, native version {:?}. Review the native installation before changing it.", record.version, native.version)));
    }
    Ok(())
}

#[derive(Debug, Clone)]
enum Action {
    Remove(String),
    Install(String, Option<String>),
    Repair(String, Option<String>),
    Record(String, ManagedPlugin),
    Forget(String),
}

impl Action {
    fn description(&self, agent: &str) -> String {
        match self {
            Self::Remove(id) => format!("Remove managed {agent} plugin '{id}'"),
            Self::Install(id, _) => format!("Install {agent} plugin '{id}'"),
            Self::Repair(id, _) => format!("Reinstall {agent} plugin '{id}'"),
            Self::Record(id, _) => format!("Update {agent} plugin record '{id}'"),
            Self::Forget(id) => format!("Retire missing {agent} plugin record '{id}'"),
        }
    }
}

fn retired_markets(agent: &str, config: &Config) -> Result<BTreeSet<String>> {
    let desired: BTreeSet<_> = marketplaces(config, agent)
        .into_iter()
        .map(marketplace_key)
        .collect();
    Ok(
        read_marketplace_marker(&marketplace_marker(agent, &config.root))?
            .into_iter()
            .filter(|market| !desired.contains(&market.key))
            .map(|market| market.native_name)
            .collect(),
    )
}

fn plan(agent: &str, directory: &Path, config: &Config) -> Result<Vec<Action>> {
    let state = read_state(agent, &config.root)?;
    let desired = desired(agent, config);
    if state.plugins.is_empty() && state.pending.is_none() && desired.is_empty() {
        return Ok(Vec::new());
    }
    if state.pending.is_some() {
        return Err(err(
            12,
            format!("Interrupted {agent} plugin operation. Run agentenv apply to recover it."),
        ));
    }
    let native = installed_plugins(agent, directory, &config.root)?;
    let retired = retired_markets(agent, config)?;
    let mut actions = Vec::new();
    let mut replacements = Vec::new();
    for (selector, record) in &state.plugins {
        if let (Some(recorded), Some(current)) = (
            &record.marketplace,
            marketplace_identity(agent, &config.root, selector)?,
        ) {
            if *recorded != current {
                return Err(err(12, format!("Marketplace provenance for {agent} plugin '{selector}' changed outside AgentEnv. Review the native installation before modifying it.")));
            }
        }
        let installed = managed_plugin(agent, &native, selector)?;
        let requested = desired.get(selector.as_str());
        let Some(installed) = installed else {
            if requested.is_none() {
                actions.push(Action::Forget(selector.clone()));
            }
            continue;
        };
        let source_changed = selector
            .rsplit_once('@')
            .is_some_and(|(_, name)| retired.contains(name));
        let remove = requested.is_none()
            || source_changed
            || requested
                .is_some_and(|constraint| !compatible(*constraint, installed.version.as_deref()));
        if remove {
            owned_matches(selector, record, installed)?;
            actions.push(Action::Remove(selector.clone()));
            if let Some(constraint) = requested {
                replacements.push(Action::Repair(
                    selector.clone(),
                    constraint.map(str::to_string),
                ));
            }
        } else {
            if record.version.is_some() || record.native_identity.is_some() {
                owned_matches(selector, record, installed)?;
            }
            let mut next = record.clone();
            next.constraint = requested.and_then(|value| value.map(str::to_string));
            next.version = installed.version.clone();
            next.native_identity = installed.identity.clone();
            if next != *record {
                actions.push(Action::Record(selector.clone(), next));
            }
        }
    }
    for (selector, constraint) in desired {
        if state.plugins.contains_key(selector) {
            if managed_plugin(agent, &native, selector)?.is_none() {
                actions.push(Action::Repair(
                    selector.into(),
                    constraint.map(str::to_string),
                ));
            }
        } else if managed_plugin(agent, &native, selector)?.is_some() {
            return Err(err(12, format!("Unowned {agent} plugin '{selector}' is already installed. Review it before applying this declaration.")));
        } else {
            actions.push(Action::Install(
                selector.into(),
                constraint.map(str::to_string),
            ));
        }
    }
    actions.extend(replacements);
    Ok(actions)
}

fn recover(agent: &str, directory: &Path, root: &Path, state: &mut State) -> Result<()> {
    let Some(intent) = state.pending.clone() else {
        return Ok(());
    };
    let native = installed_plugins(agent, directory, root)?;
    match intent {
        Intent::Install {
            selector,
            constraint,
            marketplace,
        } => {
            if let Some(installed) = managed_plugin(agent, &native, &selector)? {
                state.plugins.insert(
                    selector,
                    ManagedPlugin {
                        constraint,
                        version: installed.version.clone(),
                        marketplace,
                        native_identity: installed.identity.clone(),
                    },
                );
            }
        }
        Intent::Remove { selector } => {
            if let Some(installed) = managed_plugin(agent, &native, &selector)? {
                let record = state.plugins.get(&selector).ok_or_else(|| {
                    err(
                        12,
                        format!("Missing ownership for interrupted removal of '{selector}'."),
                    )
                })?;
                owned_matches(&selector, record, installed)?;
            } else {
                state.plugins.remove(&selector);
            }
        }
    }
    state.pending = None;
    save(agent, root, state)
}

fn marketplace_identity(agent: &str, root: &Path, selector: &str) -> Result<Option<String>> {
    let name = selector.rsplit_once('@').map(|(_, name)| name);
    Ok(read_marketplace_marker(&marketplace_marker(agent, root))?
        .into_iter()
        .find(|market| Some(market.native_name.as_str()) == name)
        .map(|market| market.key))
}

fn execute(
    agent: &str,
    directory: &Path,
    root: &Path,
    state: &mut State,
    action: &Action,
) -> Result<()> {
    match action {
        Action::Record(selector, record) => {
            state.plugins.insert(selector.clone(), record.clone());
            save(agent, root, state)?;
        }
        Action::Forget(selector) => {
            state.plugins.remove(selector);
            save(agent, root, state)?;
        }
        Action::Remove(selector) => {
            let mut args = vec!["plugin", "remove", selector.as_str(), "--json"];
            if agent == "claude" {
                let help = native_command(agent, directory, root)?
                    .args(["plugin", "uninstall", "--help"])
                    .output()
                    .map_err(|error| {
                        err(
                            12,
                            format!("Cannot check Claude uninstall options: {error}"),
                        )
                    })?;
                if !help.status.success()
                    || !String::from_utf8_lossy(&help.stdout).contains("--keep-data")
                {
                    return Err(err(12, "Claude uninstall does not support --keep-data. Update Claude before removing managed plugins."));
                }
                args = vec![
                    "plugin",
                    "uninstall",
                    selector,
                    "--scope",
                    "project",
                    "--keep-data",
                    "--json",
                ];
            }
            state.pending = Some(Intent::Remove {
                selector: selector.clone(),
            });
            save(agent, root, state)?;
            run_mutation(agent, directory, root, &args, selector)?;
            if managed_plugin(agent, &installed_plugins(agent, directory, root)?, selector)?
                .is_some()
            {
                return Err(err(
                    12,
                    format!("{agent} still reports '{selector}' after removal. Retry apply."),
                ));
            }
            state.plugins.remove(selector);
            state.pending = None;
            save(agent, root, state)?;
        }
        Action::Install(selector, constraint) | Action::Repair(selector, constraint) => {
            let marketplace = marketplace_identity(agent, root, selector)?;
            if marketplace.is_none() {
                return Err(err(
                    12,
                    format!("No managed {agent} Marketplace is registered for '{selector}'."),
                ));
            }
            let args = if agent == "claude" {
                vec![
                    "plugin",
                    "install",
                    selector.as_str(),
                    "--scope",
                    "project",
                    "--json",
                ]
            } else {
                vec!["plugin", "add", selector.as_str(), "--json"]
            };
            state.pending = Some(Intent::Install {
                selector: selector.clone(),
                constraint: constraint.clone(),
                marketplace: marketplace.clone(),
            });
            save(agent, root, state)?;
            run_mutation(agent, directory, root, &args, selector)?;
            let native = installed_plugins(agent, directory, root)?;
            let installed = managed_plugin(agent, &native, selector)?.ok_or_else(|| {
                err(
                    12,
                    format!("{agent} did not report installed plugin '{selector}'. Retry apply."),
                )
            })?;
            state.plugins.insert(
                selector.clone(),
                ManagedPlugin {
                    constraint: constraint.clone(),
                    version: installed.version.clone(),
                    marketplace,
                    native_identity: installed.identity.clone(),
                },
            );
            state.pending = None;
            save(agent, root, state)?;
            if !compatible(constraint.as_deref(), installed.version.as_deref()) {
                return Err(err(12, format!("Plugin '{selector}' installed version {:?}, which does not satisfy {:?}. Pin a compatible Marketplace source or change the constraint.", installed.version, constraint)));
            }
        }
    }
    Ok(())
}

pub(super) fn native_mutation<S: AsRef<std::ffi::OsStr>>(
    agent: &str,
    directory: &Path,
    root: &Path,
    args: &[S],
) -> Result<std::process::Output> {
    if agent == "codex" {
        return super::codex_mutation::mutate(directory, root, args);
    }
    native_command(agent, directory, root)?
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args)
        .output()
        .map_err(|error| err(12, format!("Cannot run {agent}: {error}")))
}

fn run_mutation(
    agent: &str,
    directory: &Path,
    root: &Path,
    args: &[&str],
    selector: &str,
) -> Result<()> {
    let output = native_mutation(agent, directory, root, args)?;
    if !output.status.success() {
        return Err(err(12, format!("{agent} plugin operation for '{selector}' failed ({}). Check the native CLI and retry apply to inspect the pending operation.", output.status)));
    }
    Ok(())
}

/// Remove old installations before their Marketplace can be retired.
pub(super) fn remove_before_marketplaces(
    agent: &str,
    directory: &Path,
    config: &Config,
) -> Result<Vec<String>> {
    let mut state = read_state(agent, &config.root)?;
    recover(agent, directory, &config.root, &mut state)?;
    let actions = plan(agent, directory, config)?;
    let mut changes = Vec::new();
    for action in actions
        .iter()
        .filter(|action| matches!(action, Action::Remove(_) | Action::Forget(_)))
    {
        execute(agent, directory, &config.root, &mut state, action)?;
        changes.push(action.description(agent));
    }
    Ok(changes)
}

pub fn sync_plugins(
    agent: &str,
    directory: &Path,
    config: &Config,
    names: &BTreeSet<String>,
) -> Result<Vec<String>> {
    for selector in desired(agent, config).keys() {
        if !selector
            .rsplit_once('@')
            .is_some_and(|(_, market)| names.contains(market))
        {
            return Err(err(
                12,
                format!("Plugin '{selector}' requires a registered {agent} Marketplace."),
            ));
        }
    }
    let mut state = read_state(agent, &config.root)?;
    recover(agent, directory, &config.root, &mut state)?;
    let mut changes = Vec::new();
    for action in plan(agent, directory, config)? {
        execute(agent, directory, &config.root, &mut state, &action)?;
        changes.push(action.description(agent));
    }
    Ok(changes)
}

pub fn plugin_preview(agent: &str, directory: &Path, config: &Config) -> Result<Vec<String>> {
    Ok(plan(agent, directory, config)?
        .iter()
        .map(|action| action.description(agent))
        .collect())
}

pub fn plugins_current(agent: &str, directory: &Path, config: &Config) -> bool {
    plugin_preview(agent, directory, config).is_ok_and(|actions| actions.is_empty())
}

pub(super) fn owns_native_plugin(
    agent: &str,
    root: &Path,
    selector: &str,
    native: &NativePlugin,
) -> Result<bool> {
    let state = read_state(agent, root)?;
    Ok(state
        .plugins
        .get(selector)
        .is_some_and(|record| owned_matches(selector, record, native).is_ok()))
}

pub(super) fn has_managed_plugins(agent: &str, root: &Path) -> Result<bool> {
    let state = read_state(agent, root)?;
    Ok(!state.plugins.is_empty() || state.pending.is_some())
}

pub(super) fn recover_pending_plugins(agent: &str, directory: &Path, root: &Path) -> Result<()> {
    let mut state = read_state(agent, root)?;
    recover(agent, directory, root, &mut state)
}

/// Check whether an unavailable agent has outstanding destructive reconciliation.
pub fn pending_plugin_cleanup(agent: &str, config: &Config) -> Result<bool> {
    let state = read_state(agent, &config.root)?;
    if state.pending.is_some() {
        return Ok(true);
    }
    let desired = desired(agent, config);
    let retired = retired_markets(agent, config)?;
    Ok(state.plugins.iter().any(|(selector, record)| {
        let Some(constraint) = desired.get(selector.as_str()) else {
            return true;
        };
        !compatible(*constraint, record.version.as_deref())
            || selector
                .rsplit_once('@')
                .is_some_and(|(_, name)| retired.contains(name))
    }))
}
